//! Measure the shared rules that the ranker and other programs call: the IV combinations, the Pokemon list of a
//! cup, the movesets of a custom cup, the overall ranking and the check of a team against a point budget.
//! Run with `cargo run --locked --release --example benchmark_shared`. It writes JSON with the median milliseconds.

use std::hint::black_box;
use std::time::Instant;

use pvpoke_rust::gamemaster::{Filter, FilterType, GameMaster, RankingEntry, Rules, rankings};
use pvpoke_rust::pokemon::{Arena, IvOrder, IvStat, Pokemon, generate_iv_combinations};
use pvpoke_rust::ranker::{
    self, CUSTOM_CUP, MovesOut, Moveset, RankEntry, build_overall, custom_config,
};
use pvpoke_rust::roster::{ListOptions, filtered_list};
use pvpoke_rust::teamrules::{Entry, parse_json};

const LEVEL_CAP: f64 = 50.0;
/// The team checks of one sample.
const CHECKS: usize = 200_000;

/// Prints the median time of `samples` calls of `f`, which gives a count that must be `want`.
fn measure(name: &str, samples: usize, want: usize, mut f: impl FnMut() -> usize) -> String {
    let mut times = Vec::with_capacity(samples);
    for _ in 0..samples {
        let start = Instant::now();
        let got = black_box(f());
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(got, want, "{name}");
    }
    times.sort_by(f64::total_cmp);
    format!("\"{name}\": {:.4}", times[samples / 2])
}

fn ids(values: Vec<String>, include_shadows: bool) -> Filter {
    Filter {
        filter_type: FilterType::Id,
        values,
        numbers: Vec::new(),
        leagues: Vec::new(),
        include_shadows,
    }
}

/// The same row for each Pokemon of the list, with its own moves.
fn rows<'gm>(list: &[Pokemon<'gm>]) -> Vec<RankEntry<'gm>> {
    let row = |p: &Pokemon<'gm>| RankEntry {
        species_id: p.species_id.clone(),
        species_name: p.species_name.to_string(),
        rating: 500,
        matchups: Vec::new(),
        counters: Vec::new(),
        moves: MovesOut::default(),
        moveset: Moveset {
            ids: (p
                .fast_move
                .into_iter()
                .chain(p.charged_moves.iter().flatten()))
            .map(|m| p.mv(m).id().to_string())
            .collect(),
            fast_array: false,
        },
        score: Some(80.0),
    };
    list.iter().map(row).collect()
}

/// An overall ranking file with the rows, as the ranker reads it.
fn ranking(rows: &[RankEntry]) -> Result<Vec<RankingEntry>, Box<dyn std::error::Error>> {
    let moves = |ids: &[String]| -> Vec<_> {
        (ids.iter())
            .map(|id| serde_json::json!({"moveId": id, "uses": 1}))
            .collect()
    };
    let entries: Vec<_> = (rows.iter())
        .map(|r| {
            let ids = &r.moveset.ids;
            serde_json::json!({
                "speciesId": r.species_id, "speciesName": r.species_name, "score": 80, "moveset": ids,
                "moves": {"fastMoves": moves(&ids[..1]), "chargedMoves": moves(&ids[1..])},
            })
        })
        .collect();
    Ok(rankings(&serde_json::to_vec(&entries)?)?)
}

/// Checks the sixth pick of a team against a point budget.
fn team_rule_checks() -> Result<String, Box<dyn std::error::Error>> {
    let cup = br#"{"tierRules":{"max":11,"floor":1,"tiers":[]}}"#;
    let rules = parse_json("points", cup)?;
    let entry = |i: usize| Entry {
        id: format!("species{i}"),
        group: format!("dex:{i}"),
        cost: 1.0,
        ..Entry::default()
    };
    let team: Vec<Entry> = (0..5).map(entry).collect();
    let pick = entry(5);
    let checks = || {
        let joins = |_: &usize| {
            let why = black_box(&rules).check(black_box(&team), &pick, 6);
            why.is_none()
        };
        (0..CHECKS).filter(joins).count()
    };
    Ok(measure("team_rule_checks", 21, CHECKS, checks))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let gm = GameMaster::parse(include_bytes!("../data/gamemaster.json"), Rules::PvPoke)?;
    let arena = Arena::new(1500, LEVEL_CAP);
    let list = filtered_list(&gm, &arena, None, &ListOptions::default())?;
    let mut out = Vec::new();

    let some: Vec<_> = list.iter().step_by(list.len() / 40).collect();
    for (name, count) in [("iv_combinations_all", 4096), ("iv_combinations_best", 1)] {
        let combinations = || {
            (some.iter())
                .map(|p| {
                    let (sort, order) = (IvStat::Overall, IvOrder::Descending);
                    generate_iv_combinations(p, &arena, sort, order, count, &[], 0).len()
                })
                .sum()
        };
        out.push(measure(name, 21, combinations(), combinations));
    }

    let bans: Vec<_> = (list.iter().step_by(3))
        .map(|p| p.species_id.clone())
        .collect();
    let options = ListOptions {
        exclude: &[ids(bans, false)],
        ..ListOptions::default()
    };
    let cup_list = || filtered_list(&gm, &arena, None, &options).map_or(0, |l| l.len());
    out.push(measure("list_with_bans", 21, cup_list(), cup_list));

    let rows = rows(&list);
    let all = ranking(&rows)?;
    let custom = gm.cup_by_name(CUSTOM_CUP).ok_or("missing custom cup")?;
    let config = custom_config(custom.clone(), 1500, Some(all), None, Vec::new());
    let movesets = || ranker::pokemon_list(&gm, &config).map_or(0, |l| l.len());
    out.push(measure("custom_cup_movesets", 21, movesets(), movesets));

    let overall = || {
        build_overall(&gm, CUSTOM_CUP, 1500, [&rows; 5], &config.overrides)
            .map_or(0, |r| r.overall.len())
    };
    out.push(measure("overall_with_overrides", 21, rows.len(), overall));

    out.push(team_rule_checks()?);
    println!("{{\"benchmarks\": {{{}}}}}", out.join(", "));
    Ok(())
}
