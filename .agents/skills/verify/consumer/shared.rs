//! `shared <data directory> <output directory> <cup>/<cp>...`: call each shared rule, print what a program sees and
//! stop at the first wrong value.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use common::{Result, SPREADS, battle_lines, game_master, parse_format};
use pvpoke_rust::alternates;
use pvpoke_rust::battle::Battle;
use pvpoke_rust::damage::TYPE_NAMES;
use pvpoke_rust::gamemaster::{
    GameMaster, LEAGUES, RANKING_CATEGORIES, RankingEntry, base_id, override_path, ranking_path,
    rankings, trim_rankings,
};
use pvpoke_rust::pokemon::{
    Arena, CPMS, Ivs, Pokemon, cp_at, cpm_by_level, for_each_highest_level, highest_level,
    auto_select_moves, iv_spreads, level_index, select_moveset, set_start_hp_fraction, start_hp_at, stats_at,
};
use pvpoke_rust::ranker::ranking_rows;
use pvpoke_rust::roster::{Exclusion, ListOptions, exclusions, filtered_list};
use pvpoke_rust::teamranker::cmp_f64;
use pvpoke_rust::teamrules::{Entry, RuleFields, Rules, Species, group_key, parse, parse_json};

fn expect<T: PartialEq + std::fmt::Debug>(what: &str, got: &T, want: &T) -> Result<()> {
    println!("{what}: {got:?}");
    if got == want {
        Ok(())
    } else {
        Err(format!("{what}: {got:?} is not {want:?}").into())
    }
}

/// The best spreads by stat product, from the search of all spreads. A stable sort keeps the order of equal spreads.
fn best_spreads(gm: &GameMaster, species: &str, cp: i32) -> Result<Vec<(f64, Ivs, i32)>> {
    let base = gm
        .pokemon_by_id(species)
        .ok_or("unknown species")?
        .base_stats;
    let last = level_index(50.0).ok_or("level 50")?;
    let mut table = Vec::new();
    for_each_highest_level(base, 0, 0..=last, cp, |ivs, found| {
        table.push((ivs, found));
    });
    let mut best = Vec::new();
    for ((ivs, found), spread) in table.iter().zip(iv_spreads(0)) {
        let one = highest_level(base, spread, 0..=last, cp);
        let same = one.map(|c| (level_index(c.level), c.ivs, c.cp));
        if *ivs != spread || same != found.map(|(index, cp)| (Some(index), spread, cp)) {
            return Err(format!("{species} {spread:?}: {one:?} is not {found:?}").into());
        }
        if let Some(c) = one {
            if cp_at(base, c.ivs, CPMS[level_index(c.level).ok_or("level")?]) != c.cp || c.cp > cp {
                return Err(format!("{species}: wrong CP in {c:?}").into());
            }
            best.push((c.overall, c));
        }
    }
    expect(&format!("{species} spreads"), &table.len(), &4096)?;
    best.sort_by(|a, b| cmp_f64(b.0, a.0));
    best.truncate(SPREADS);
    Ok((best.iter()).map(|(_, c)| (c.level, c.ivs, c.cp)).collect())
}

fn ivs(gm: &GameMaster) -> Result<()> {
    let best = best_spreads(gm, "medicham", 1500)?;
    for (rank, spread) in best.iter().enumerate() {
        println!("medicham rank {}: {spread:?}", rank + 1);
    }
    let rank1 = Ivs {
        atk: 5,
        def: 15,
        hp: 15,
    };
    expect("medicham rank 1 IVs", &best[0].1, &rank1)?;

    // The game shows at least 10 CP. Weak Pokemon of level 1 are below it.
    let arena = Arena::new(1500, 50.0);
    let zero = Ivs::default();
    let mut below = 0;
    for data in &gm.pokemon {
        for level in [1.0, 1.5, 2.0, 5.0] {
            let mut p = Pokemon::new(gm, &data.species_id, 0, &arena)?;
            p.set_level(level);
            p.initialize(false, &arena)?;
            let cpm = cpm_by_level(level).ok_or("level")?;
            let cp = cp_at(data.base_stats, zero, cpm);
            let stats = stats_at(data.base_stats, zero, cpm);
            let id = &data.species_id;
            if p.ivs != zero || cp.max(10) != p.cp || (stats != p.stats && id != "shedinja") {
                return Err(format!("{id} at level {level}: {cp}, {stats:?}, {p:?}").into());
            }
            below += usize::from(cp < 10);
            if id == "magikarp" {
                println!(
                    "magikarp level {level} 0/0/0: cp_at {cp}, CP {}, {stats:?}",
                    p.cp
                );
            }
        }
    }
    println!("{below} low-level Pokemon have a cp_at below 10 and a CP of 10");
    if below == 0 {
        return Err("no Pokemon is below 10 CP".into());
    }
    Ok(())
}

fn start_hp(gm: &GameMaster) -> Result<()> {
    let mut battle = Battle::new();
    let arena = Arena::new(battle.cp, battle.level_cap);
    let mut p = Pokemon::new(gm, "medicham", 0, &arena)?;
    p.initialize_at_cp(&arena)?;
    let full = p.stats.hp;
    println!("medicham maximum HP: {full}");
    for (fraction, want) in [(0.0, 1), (0.001, 1), (0.5, full / 2), (1.0, full)] {
        set_start_hp_fraction(&mut p, fraction);
        expect(
            &format!("set_start_hp_fraction {fraction}"),
            &p.start_hp,
            &want,
        )?;
    }
    expect("start_hp_at 0.001", &start_hp_at(&p, 0.001), &0)?;
    p.set_start_hp(0);
    expect("set_start_hp 0 is full HP", &p.start_hp, &full)?;

    // A battle starts with the HP of the fraction.
    let mut foe = Pokemon::new(gm, "azumarill", 1, &arena)?;
    foe.initialize_at_cp(&arena)?;
    set_start_hp_fraction(&mut p, 0.0);
    let mut pair = [p, foe];
    for slot in 0..2 {
        battle.set_new_pokemon(&mut pair, slot, slot)?;
    }
    battle.simulate(&mut pair)?;
    expect("battle start HP", &battle.starting_values()[0].hp, &1)?;
    expect("battle winner slot", &battle.winner().slot, &Some(1))
}

/// Two Pokemon with 1 shield each and their best moves.
fn matchup<'gm>(gm: &'gm GameMaster, ids: [&str; 2]) -> Result<[Pokemon<'gm>; 2]> {
    let arena = Arena::new(1500, 50.0);
    let mut pair = [
        Pokemon::new(gm, ids[0], 0, &arena)?,
        Pokemon::new(gm, ids[1], 1, &arena)?,
    ];
    for p in &mut pair {
        p.initialize_at_cp(&arena)?;
        auto_select_moves(p, 2, &arena)?;
        p.set_shields(1);
    }
    Ok(pair)
}

fn battle_rating(p: &Pokemon, opponent: &Pokemon) -> i32 {
    p.battle_rating(Some(opponent))
}

fn alternate_results(gm: &GameMaster) -> Result<()> {
    let pair = matchup(gm, ["charizard", "dewgong"])?;
    let found = alternates::run(&Battle::new(), &pair, 100_000, battle_rating, |_, _| Ok(()))?;
    let [own, other] = found.sides.each_ref().map(|s| s.movesets);
    println!("charizard {own} x dewgong {other}");
    println!("battles {}", found.battles);
    expect("crossed battles", &(found.battles > own * other * 9), &true)?;
    // The first row of each side, played alone, has the same rating.
    for (slot, side) in found.sides.iter().enumerate() {
        let row = &side.rows[0];
        println!("side {slot} first row: {row:?}");
        let mut alone = pair.clone();
        let (fast, charged) = (row.moveset.fast, &row.moveset.charged);
        let arena = Arena::new(1500, 50.0);
        select_moveset(&mut alone[slot], Some(fast), Some(charged), &arena)?;
        let mut battle = Battle::new();
        for i in 0..2 {
            battle.set_new_pokemon(&mut alone, i, i)?;
        }
        battle.simulate(&mut alone)?;
        expect("the battle alone", &battle.battle_ratings()[0], &row.outcome.rating)?;
    }

    let mut pair = matchup(gm, ["florges", "corsola_galarian"])?;
    let arena = Arena::new(1500, 50.0);
    let moves = ["CHILLING_WATER", "MOONBLAST"];
    select_moveset(&mut pair[0], Some("FAIRY_WIND"), Some(&moves), &arena)?;
    let moves = ["NIGHT_SHADE", "POWER_GEM"];
    select_moveset(&mut pair[1], Some("ASTONISH"), Some(&moves), &arena)?;
    pair.iter_mut().for_each(|p| p.set_shields(0));
    let found = alternates::run(&Battle::new(), &pair, 0, battle_rating, |_, _| Ok(()))?;
    let plays = found.sides[0].plays.iter();
    let plays: Vec<_> = plays.map(|p| (p.moves, p.outcome.winner)).collect();
    let want = vec![
        (None, Some(1)),
        (Some(["MOONBLAST"; 2]), Some(0)),
        (Some(["CHILLING_WATER"; 2]), Some(1)),
    ];
    expect("florges plays", &plays, &want)?;

    let pair = matchup(gm, ["smeargle", "mew"])?;
    let found = alternates::run(&Battle::new(), &pair, 100_000, battle_rating, |_, _| Ok(()))?;
    expect("smeargle rows", &found.sides[0].rows.len(), &1)?;
    expect("mew rows", &found.sides[1].rows.len(), &found.sides[1].movesets)?;
    expect("in the limit", &(found.battles <= 100_000), &true)
}

fn eligibility(gm: &GameMaster, formats: &[String]) -> Result<()> {
    let reasons = |cup: &str, cp: i32, species: &str| -> Result<Vec<Exclusion>> {
        let cup = gm.cup_by_name(cup).ok_or("unknown cup")?;
        let options = ListOptions {
            include: &cup.include,
            exclude: &cup.exclude,
            ..ListOptions::default()
        };
        let arena = Arena::new(cp, cup.own_level_cap().unwrap_or(50.0));
        Ok(exclusions(gm, &arena, Some(cup), &options, species)?)
    };
    use Exclusion::{Filters, LeagueBan, ShadowLevel};
    let banned = &gm.great_league_ineligible[0];
    let got = reasons("all", 1500, banned)?;
    println!("banned {banned} in all/1500: {got:?}");
    if !got.contains(&LeagueBan) || reasons("all", 2500, banned)?.contains(&LeagueBan) {
        return Err(format!("{banned} must be banned only below 2500 CP").into());
    }
    expect(
        "steelix in fantasy/1500",
        &reasons("fantasy", 1500, "steelix")?,
        &vec![],
    )?;
    expect(
        "medicham in fantasy/1500",
        &reasons("fantasy", 1500, "medicham")?,
        &vec![Filters],
    )?;
    let too_strong = (gm.pokemon.iter())
        .map(|d| d.species_id.as_str())
        .find(|id| reasons("little", 500, id).is_ok_and(|r| r.contains(&ShadowLevel)));
    let too_strong = too_strong.ok_or("no Shadow Pokemon is too strong for 500 CP")?;
    println!(
        "too strong for little/500: {too_strong} {:?}",
        reasons("little", 500, too_strong)?
    );

    for format in formats {
        let (name, cp) = parse_format(format)?;
        let cup = gm.cup_by_name(name).ok_or("unknown cup")?;
        let options = ListOptions {
            include: &cup.include,
            exclude: &cup.exclude,
            ..ListOptions::default()
        };
        let arena = Arena::new(cp, cup.own_level_cap().unwrap_or(50.0));
        let list = filtered_list(gm, &arena, Some(cup), &options)?;
        let mut listed = list.iter().map(|p| p.species_id.as_str()).peekable();
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for data in &gm.pokemon {
            let id = data.species_id.as_str();
            let why = exclusions(gm, &arena, Some(cup), &options, id)?;
            if listed.next_if_eq(&id).is_some() != why.is_empty() {
                return Err(format!("{id} in {format}: the list and {why:?} disagree").into());
            }
            for rule in why {
                *counts.entry(format!("{rule:?}")).or_default() += 1;
            }
        }
        println!("{format}: {} listed, left out by {counts:?}", list.len());
    }
    Ok(())
}

/// The picks that join in order, each with the name of the rule that blocks it, or "joins".
fn picks(gm: &GameMaster, rules: &Rules, size: usize, ids: &[&str]) -> Result<Vec<&'static str>> {
    let mut team: Vec<Entry> = Vec::new();
    let mut results = Vec::new();
    for id in ids {
        let data = gm.pokemon_by_id(id).ok_or("unknown species")?;
        let entry = rules.entry(&Species {
            id,
            group: group_key(data.dex, "", "", id),
            dex: data.dex,
            types: data.types.iter().map(|t| t.as_str()).collect(),
            tags: &data.tags,
        });
        if let Some(why) = rules.check(&team, &entry, size) {
            println!("  {}", why.message(&data.species_name, "the member"));
            results.push(why.kind());
        } else {
            team.push(entry);
            results.push("joins");
        }
    }
    Ok(results)
}

fn team_rules(gm: &GameMaster) -> Result<()> {
    let open = gm.cup_by_name("all").ok_or("no open cup")?;
    let default = parse(&open.name, &RuleFields::of_cup(open))?;
    let ids = [
        "charizard",
        "charizard_shadow",
        "gyarados_mega",
        "steelix_mega",
        "azumarill",
    ];
    expect(
        "default rules",
        &picks(gm, &default, 6, &ids)?,
        &vec![
            "joins",
            "duplicateSpeciesGroup",
            "joins",
            "secondMega",
            "joins",
        ],
    )?;
    // Each cup has one rule, and the last pick of its list breaks it.
    let ids = ["medicham", "azumarill", "steelix"];
    let water = r#"[{"filterType":"type","values":["water","fighting"]}]"#;
    let steel = r#"[{"filterType":"type","values":["steel"]}]"#;
    let cups = [
        (
            "factionMismatch",
            format!(r#"{{"factions":[{{"pool":{water}}}]}}"#),
        ),
        (
            "limitMinimum",
            format!(r#"{{"limits":[{{"name":"A","pool":{water},"min":3}}]}}"#),
        ),
        (
            "slotTaken",
            format!(r#"{{"slots":[{{"pool":{water}}},{{"pool":{water}}}]}}"#),
        ),
        (
            "pointLimitExceeded",
            format!(
                r#"{{"points":{{"budget":0.5,"floor":0.1,"costs":[{{"points":0.4,"pool":{steel}}}]}}}}"#
            ),
        ),
        (
            "joins",
            format!(
                r#"{{"points":{{"budget":0.6,"floor":0.1,"costs":[{{"points":0.4,"pool":{steel}}}]}}}}"#
            ),
        ),
    ];
    for (want, rules) in cups {
        let rules = parse_json("mine", format!(r#"{{"teamRules":{rules}}}"#).as_bytes())?;
        expect(want, &picks(gm, &rules, 3, &ids)?.pop(), &Some(want))?;
    }
    let wrong = parse_json("mine", br#"{"teamRules":{"budget":1}}"#);
    expect("an unknown rule is an error", &wrong.is_err(), &true)
}

/// Trims a ranking file and gives its new size. A run must read the same entries from it.
fn trimmed_size(path: &str, file: &[u8]) -> Result<usize> {
    let trimmed = trim_rankings(file)?;
    let mut want = rankings(file)?;
    want.iter_mut().for_each(RankingEntry::trim);
    if rankings(&trimmed)? != want {
        return Err(format!("{path}: the trimmed file has other entries").into());
    }
    Ok(trimmed.len())
}

fn files(gm: &GameMaster, data: &Path) -> Result<()> {
    expect("types", &TYPE_NAMES.len(), &18)?;
    // Each ranking file of the data directory has a path that the library gives, and it reads.
    let (mut read, mut size, mut trimmed) = (0, 0, 0);
    for dir in fs::read_dir(data.join("rankings"))? {
        let dir = dir?;
        let cup = dir.file_name().into_string().map_err(|_| "file name")?;
        let mut named = 0;
        for category in RANKING_CATEGORIES {
            for cp in LEAGUES {
                let path = ranking_path(&cup, category, cp);
                let Ok(bytes) = fs::read(data.join(&path)) else {
                    continue;
                };
                named += 1;
                let rows = ranking_rows(&bytes)?;
                if rows.is_empty() || rows.iter().any(|r| r.species_id.is_empty()) {
                    return Err(format!("{path}: a row without a species").into());
                }
                size += bytes.len();
                trimmed += trimmed_size(&path, &bytes)?;
            }
        }
        let mut found = 0;
        for category in fs::read_dir(dir.path())? {
            found += fs::read_dir(category?.path())?.count();
        }
        if named == 0 || named != found {
            return Err(format!("rankings/{cup}: {named} of {found} files have a path").into());
        }
        read += named;
    }
    println!("{read} ranking files read");
    println!("{size} bytes trimmed to {trimmed}");
    let no_score = trim_rankings(br#"[{"speciesId":"medicham"}]"#);
    expect(
        "a trim without a score is an error",
        &no_score.is_err(),
        &true,
    )?;

    // Each override file of the data directory has the path that the library gives.
    let mut overrides = 0;
    for dir in fs::read_dir(data.join("overrides"))? {
        let cup = dir?.file_name().into_string().map_err(|_| "file name")?;
        let named = (LEAGUES.iter()).filter(|cp| data.join(override_path(&cup, **cp)).is_file());
        let named = named.count();
        if named != fs::read_dir(data.join("overrides").join(&cup))?.count() {
            return Err(format!("overrides/{cup} has a file without a path").into());
        }
        overrides += named;
    }
    println!("{overrides} override files found");

    let path = ranking_path("all", "overall", 1500);
    for row in ranking_rows(&fs::read(data.join(&path))?)?.iter().take(3) {
        println!("{path}: {row:?}");
    }
    let alias = gm.cup_by_name("championshipseries").ok_or("no alias cup")?;
    expect(
        "championshipseries reads the rankings of",
        &alias.ranking_cup(),
        &"all",
    )?;
    let own = gm.cup_by_name("fantasy").ok_or("no cup")?;
    expect(
        "fantasy reads the rankings of",
        &own.ranking_cup(),
        &"fantasy",
    )?;
    expect(
        "base_id swampert_shadow",
        &base_id("swampert_shadow").as_ref(),
        &"swampert",
    )?;
    expect(
        "base_id medicham",
        &base_id("medicham").as_ref(),
        &"medicham",
    )
}

/// Every order of the input gives the same sorted list.
fn order() -> Result<()> {
    let values = [
        f64::NAN,
        3.0,
        f64::NEG_INFINITY,
        -1.0,
        f64::NAN,
        1e9,
        f64::INFINITY,
    ];
    let text = |l: &[f64]| format!("{l:?}");
    let mut lists = vec![Vec::new()];
    for v in values {
        lists = (lists.iter())
            .flat_map(|l: &Vec<f64>| {
                (0..=l.len()).map(move |at| {
                    let mut l = l.clone();
                    l.insert(at, v);
                    l
                })
            })
            .collect();
    }
    let count = lists.len();
    let mut results: Vec<String> = Vec::new();
    for mut list in lists {
        list.sort_by(|a, b| cmp_f64(*a, *b));
        results.push(text(&list));
    }
    results.dedup();
    println!("{count} input orders");
    let want = "[NaN, NaN, -inf, -1.0, 3.0, 1000000000.0, inf]".to_string();
    expect("sorted lists", &results, &vec![want])?;
    // A long list uses the part of the sort that can panic on an inconsistent order.
    let mut long: Vec<f64> = (0..5000).map(|i| f64::from(i * 7919 % 5003)).collect();
    long.iter_mut().step_by(3).for_each(|v| *v = f64::NAN);
    long.sort_by(|a, b| cmp_f64(*a, *b));
    let split = long.iter().filter(|v| v.is_nan()).count();
    let ordered = long[..split].iter().all(|v| v.is_nan()) && long[split..].is_sorted();
    expect("5000 values with NaN in order", &ordered, &true)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data, out, formats @ ..] = args.as_slice() else {
        return Err("usage: shared <data directory> <output directory> <cup>/<cp>...".into());
    };
    let (data, out) = (Path::new(data), Path::new(out));
    let gm = game_master(data)?;
    println!("== IV spreads");
    ivs(&gm)?;
    println!("== Movesets");
    let battles = battle_lines(&gm, data, |p, fast, charged, arena| {
        select_moveset(p, Some(fast), Some(charged), arena)
    })?;
    println!("{} battles in shared-battles.txt", battles.lines().count());
    fs::write(out.join("shared-battles.txt"), battles)?;
    println!("== Start HP");
    start_hp(&gm)?;
    alternate_results(&gm)?;
    println!("== Eligibility");
    eligibility(&gm, formats)?;
    println!("== Team rules");
    team_rules(&gm)?;
    println!("== Ranking files");
    files(&gm, data)?;
    println!("== Order with NaN");
    order()
}
