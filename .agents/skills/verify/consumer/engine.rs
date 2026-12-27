//! `engine <data directory> <output directory> <cup>/<cp>...`: write the files that a program gets from the engine.
//! It calls only functions that are older than the shared rules, so the same source builds against an old commit.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use common::{Result, SPREADS, battle_lines, game_master, parse_format};
use pvpoke_rust::gamemaster::GameMaster;
use pvpoke_rust::pokemon::{
    Arena, IvOrder, IvStat, MoveSlot, Pokemon, generate_iv_combinations, select_move,
};
use pvpoke_rust::ranker::{self, Config, RunOptions, encode};
use pvpoke_rust::roster::{ListOptions, filtered_list};

/// The reader that `ranker::sources_config` calls.
fn read_file(data: &Path, path: &str) -> std::result::Result<Option<Vec<u8>>, String> {
    match fs::read(data.join(path)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{path}: {e}")),
    }
}

fn write_file(root: &Path, path: &str, bytes: &[u8]) -> Result<()> {
    let file = root.join(path);
    fs::create_dir_all(file.parent().ok_or("no parent directory")?)?;
    fs::write(file, bytes)?;
    Ok(())
}

/// The seven ranking files of one run.
fn write_rankings(gm: &GameMaster, config: &Config, name: &str, out: &Path) -> Result<()> {
    let (run, overall) = ranker::pipeline(gm, config, RunOptions::default())?;
    let mut files: BTreeMap<&str, Vec<u8>> = (run.scenarios.iter())
        .map(|s| (s.slug.as_str(), encode(&s.entries)))
        .collect();
    files.insert("overall", encode(&overall.overall));
    files.insert("consistency", encode(&overall.consistency));
    for (category, bytes) in files {
        let path = format!("rankings/{name}/{category}/rankings-{}.json", config.cp);
        write_file(out, &path, &bytes)?;
    }
    println!(
        "{name}/{}: {} species, {} battles",
        config.cp,
        overall.overall.len(),
        run.real_cells
    );
    Ok(())
}

/// The custom rankings of a cup with the species of `like` and the default movesets.
fn custom(gm: &GameMaster, data: &Path, like: &str, cp: i32) -> Result<Config> {
    let mut cup = gm.cup_by_name(like).ok_or("unknown cup")?.clone();
    cup.name = ranker::CUSTOM_CUP.to_string();
    let mut read = |path: &str| read_file(data, path);
    let all = ranker::overall_file(&mut read, "all", cp)?;
    let mega = ranker::overall_file(&mut read, "mega", cp)?;
    Ok(ranker::custom_config(cup, cp, all, mega, Vec::new()))
}

fn rosters(gm: &GameMaster, formats: &[String]) -> Result<String> {
    let mut text = String::new();
    for format in formats {
        let (cup, cp) = parse_format(format)?;
        let cup = gm.cup_by_name(cup).ok_or("unknown cup")?;
        let arena = Arena::new(cp, cup.level_cap.unwrap_or(50.0));
        let options = ListOptions {
            include: &cup.include,
            exclude: &cup.exclude,
            ..ListOptions::default()
        };
        let list = filtered_list(gm, &arena, Some(cup), &options)?;
        let ids: Vec<_> = list.iter().map(|p| p.species_id.as_str()).collect();
        writeln!(text, "{format} {}", ids.join(" "))?;
    }
    Ok(text)
}

/// The best spreads of each species by stat product.
fn iv_ranks(gm: &GameMaster, cp: i32) -> Result<String> {
    let mut text = String::new();
    let arena = Arena::new(cp, 50.0);
    let (sort, order) = (IvStat::Overall, IvOrder::Descending);
    for data in &gm.pokemon {
        let mut p = Pokemon::new(gm, &data.species_id, 0, &arena)?;
        p.initialize_at_cp(&arena)?;
        let best = generate_iv_combinations(&p, &arena, sort, order, SPREADS, &[], 0);
        let spreads: Vec<_> = (best.iter())
            .map(|c| {
                format!(
                    "{}/{}/{}/{}/{}",
                    c.level, c.ivs.atk, c.ivs.def, c.ivs.hp, c.cp
                )
            })
            .collect();
        writeln!(text, "{} {}", data.species_id, spreads.join(" "))?;
    }
    Ok(text)
}

/// The CP of each species at level 1 with IVs of 0.
fn lowest_cp(gm: &GameMaster) -> Result<String> {
    let mut text = String::new();
    let arena = Arena::new(1500, 50.0);
    for data in &gm.pokemon {
        let mut p = Pokemon::new(gm, &data.species_id, 0, &arena)?;
        p.set_level(1.0);
        p.initialize(false, &arena)?;
        writeln!(text, "{} {}", data.species_id, p.cp)?;
    }
    Ok(text)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data, out, formats @ ..] = args.as_slice() else {
        return Err("usage: engine <data directory> <output directory> <cup>/<cp>...".into());
    };
    let (data, out) = (Path::new(data), Path::new(out));
    let gm = game_master(data)?;

    write_file(out, "rosters.txt", rosters(&gm, formats)?.as_bytes())?;
    write_file(out, "level-1.txt", lowest_cp(&gm)?.as_bytes())?;
    for cp in [500, 1500, 2500] {
        let ranks = iv_ranks(&gm, cp)?;
        write_file(out, &format!("ivs-{cp}.txt"), ranks.as_bytes())?;
    }
    // The calls that a program made before `select_moveset`.
    let battles = battle_lines(&gm, data, |p, fast, charged, arena| {
        select_move(p, MoveSlot::Fast, fast, 0, false, arena)?;
        select_move(p, MoveSlot::Charged, &charged[0], 0, false, arena)?;
        let second = charged.get(1).map_or("none", String::as_str);
        select_move(p, MoveSlot::Charged, second, 1, false, arena)
    })?;
    write_file(out, "battles.txt", battles.as_bytes())?;

    for format in formats {
        let (cup, cp) = parse_format(format)?;
        let config = ranker::sources_config(&gm, cup, cp, &mut |path| read_file(data, path))?;
        write_rankings(&gm, &config, cup, out)?;
    }
    write_rankings(&gm, &custom(&gm, data, "mega", 1500)?, "custom", out)
}
