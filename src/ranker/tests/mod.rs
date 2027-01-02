//! Tests of the scoring rules and overall formula.

mod custom;
mod lists;
mod overall;

use super::encode;
use super::output::{MovesOut, Moveset, RankEntry};
use super::overall::overall_score;
use super::rows::{Match, Ratings};
use super::score::{
    Board, CUSTOM_ITERATIONS, RowScore, best_of, iterations, scale_score, score_passes, score_row,
    sort_desc_by_key,
};

fn matches(ratings: &[(f64, f64)]) -> Vec<Match> {
    ratings
        .iter()
        .enumerate()
        .map(|(j, &(adj, adj_op))| {
            Match::new(
                j,
                Ratings {
                    rating: adj as i32,
                    adj,
                    op: adj_op as i32,
                    adj_op,
                },
            )
        })
        .collect()
}

/// A list a, b, c with targets a, b: when every target is cut after it scored, each row has a positive score
/// over no weight. That score is unbounded (PvPoke's Infinity): above every score, a best score that cuts
/// nothing in the next pass, and null in the ranking file.
#[test]
fn unbounded_row_score() {
    let board = Board {
        rows: 3,
        targets: &[0, 1],
        weights: &[1.0, 1.0],
    };
    let mut rows: Vec<Vec<Match>> = (0..3).map(|_| matches(&[(600.0, 400.0); 2])).collect();
    let pass0 = [10.0, 10.0, 1000.0].map(RowScore::Value);

    // Pass 0: the targets score 10 of 1000, below the 0.1 cutoff.
    let best = best_of(&pass0);
    let pass1: Vec<RowScore> = (0..3)
        .map(|i| score_row(&board, i, &mut rows[i], &pass0, 0, best, false).unwrap())
        .collect();
    assert_eq!(pass1, [RowScore::Unbounded; 3]);

    // Pass 1: the best score is unbounded, so no ratio has a value and nothing is cut: each target weighs 1.
    let best = best_of(&pass1);
    assert_eq!(best, RowScore::Unbounded);
    for (i, row) in rows.iter_mut().enumerate() {
        let s = score_row(&board, i, row, &pass1, 1, best, false).unwrap();
        assert_eq!(s, RowScore::Value(600.0), "row {i} pass 1");
    }

    // The order: unbounded first. A score under an unbounded best is 0, an unbounded one has no value.
    let (unbounded, finite) = (RowScore::Unbounded, RowScore::Value(500.0));
    let mut order = [finite, unbounded, RowScore::Value(700.0)];
    sort_desc_by_key(&mut order, |s| s.key());
    assert_eq!(order, [unbounded, RowScore::Value(700.0), finite]);
    assert_eq!(scale_score(finite, unbounded), Some(0.0));
    for (s, h) in [
        (unbounded, unbounded),
        (unbounded, finite),
        (finite, RowScore::Value(0.0)),
        (RowScore::NoValue, finite),
    ] {
        assert_eq!(scale_score(s, h), None, "scale_score({s:?}, {h:?})");
    }
    assert_eq!(scale_score(RowScore::Value(250.0), finite), Some(50.0));

    let entry = RankEntry {
        species_id: "a".into(),
        species_name: "A".into(),
        rating: 500,
        matchups: vec![],
        counters: vec![],
        moves: MovesOut::default(),
        moveset: Moveset {
            ids: vec![],
            fast_array: false,
        },
        score: scale_score(unbounded, finite),
    };
    let file = String::from_utf8(encode(&[entry])).unwrap();
    assert!(file.contains(r#""score":null"#), "{file}");
}

/// PvPoke's cutoff (Ranker.js, rankings[j].scores[n]) reads the score of the row at the target's index, also
/// when the targets are not the whole list (list a, b, c and targets b, c). Target b is at index 0, so its cutoff
/// reads row a: with a at 10 of 1000, the match against b is scored and then weighs 0.
#[test]
fn cutoff_reads_the_row_at_the_target_index() {
    let board = Board {
        rows: 3,
        targets: &[1, 2],
        weights: &[1.0, 1.0],
    };
    let (vs_b, vs_c) = (600.0, 400.0);
    let mut row = matches(&[(vs_b, 1000.0 - vs_b), (vs_c, 1000.0 - vs_c)]);
    let mut scores = [10.0, 1000.0, 1000.0].map(RowScore::Value);
    let s = score_row(
        &board,
        0,
        &mut row.clone(),
        &scores,
        0,
        best_of(&scores),
        false,
    )
    .unwrap();
    assert_eq!(
        s,
        RowScore::Value(vs_b + vs_c),
        "both matches over the weight of c"
    );

    // With row a above the cutoff, no target is cut: the mean of the two matches.
    scores[0] = RowScore::Value(1000.0);
    let s = score_row(&board, 0, &mut row, &scores, 0, best_of(&scores), false).unwrap();
    assert_eq!(s, RowScore::Value((vs_b + vs_c) / 2.0));
}

/// Ranker.js runs 7 weighted scoring passes for a custom cup and 1 for every other cup. Each pass applies the
/// soft cap to the adjusted rating of a win again.
#[test]
fn scoring_passes_by_cup() {
    assert_eq!(CUSTOM_ITERATIONS, 7);
    for (cup, want) in [("custom", 7), ("all", 1), ("golden-cup", 1)] {
        assert_eq!(iterations(cup), want, "cup {cup}");
    }
    let board = Board {
        rows: 2,
        targets: &[0, 1],
        weights: &[1.0, 1.0],
    };
    for n in [1, 7] {
        let mut rows: Vec<super::rows::Row> = (0..2)
            .map(|_| super::rows::Row {
                species_name: String::new(),
                rating: 500,
                matches: matches(&[(800.0, 200.0), (400.0, 600.0)]),
                totals: vec![],
            })
            .collect();
        score_passes(&board, &mut rows, n, false, 1).unwrap();
        let mut want = 800.0;
        for _ in 0..n {
            want = 700.0 + f64::powf(want - 700.0, 0.5);
        }
        assert_eq!(rows[0].matches[0].adj_rating, want, "{n} passes");
    }
}

/// The weighted mean and the low-score adjustment.
#[test]
fn overall_score_examples() {
    let floor_tenth = |x: f64| (x * 10.0).floor() / 10.0;
    let s = overall_score([88.0, 87.4, 90.2, 94.7, 94.3], 94.0);
    assert!((s - 92.9170370516607).abs() <= 1e-12, "{s}");
    assert_eq!(floor_tenth(s * 0.25 + 95.0 * 0.75), 94.4);
    // The low-score rule: attackers 70 and consistency 72 are both at most 75.
    let s = overall_score([50.0, 60.0, 55.0, 58.0, 70.0], 72.0);
    assert!((s - 64.91401615194006).abs() <= 1e-12, "low rule {s}");
    assert_eq!(floor_tenth(s), 64.9);
}

#[test]
fn parallel_rows_match_the_serial_battles_and_scores() {
    use super::{Config, MoveSelectMode, RunOptions, run};
    use crate::gamemaster::{GameMaster, Rules, rankings};
    use std::num::NonZeroUsize;

    let gm = GameMaster::parse(
        include_bytes!("../../../data/gamemaster.json"),
        Rules::PvPoke,
    )
    .unwrap();
    let mut cfg = Config::new(1500, gm.cup_by_name("all").unwrap().clone());
    cfg.species = Some(
        [
            "aegislash_shield",
            "altaria",
            "azumarill",
            "blastoise",
            "charizard",
            "cramorant",
            "dragonite",
            "gengar",
            "machamp",
            "mimikyu",
            "minior_core",
            "morpeko_full_belly",
            "registeel",
            "swampert",
            "venusaur",
            "wigglytuff",
        ]
        .map(String::from)
        .into(),
    );
    let registeel = br#"[{
        "speciesId":"registeel",
        "moves":{
            "fastMoves":[{"moveId":"LOCK_ON"}],
            "chargedMoves":[{"moveId":"FOCUS_BLAST"},{"moveId":"ZAP_CANNON"}]
        }
    }]"#;
    cfg.ranking_data = Some(rankings(registeel).unwrap());

    let compare = |cfg: &Config| {
        let run = |workers| {
            let workers = NonZeroUsize::new(workers);
            run(
                &gm,
                cfg,
                RunOptions {
                    matrix: true,
                    workers,
                },
            )
            .unwrap()
        };
        let expected = run(1);
        let actual = run(3);
        assert_eq!(actual.real_cells, expected.real_cells);
        assert_eq!(actual.scenarios.len(), expected.scenarios.len());
        for (a, b) in actual.scenarios.iter().zip(&expected.scenarios) {
            assert_eq!(a.slug, b.slug);
            assert_eq!(a.matrix, b.matrix, "{}", a.slug);
            assert_eq!(a.entries, b.entries, "{}", a.slug);
        }
    };
    compare(&cfg);
    cfg.cup.filter_targets = true;
    cfg.all_overall =
        Some(rankings(br#"[{"speciesId":"charizard"},{"speciesId":"minior_core"}]"#).unwrap());
    compare(&cfg);
    cfg.move_select_mode = MoveSelectMode::Auto;
    compare(&cfg);
}

/// Morpeko in Hangry Mode carries the damage of Aura Wheel from one battle to the next. Each number of workers gives the
/// ratings of PvPoke, which plays the scenarios one after the other.
#[test]
fn a_form_move_keeps_its_damage_in_the_reference_order() {
    use super::{Config, RunOptions, run};
    use crate::gamemaster::{GameMaster, Rules, rankings};
    use std::num::NonZeroUsize;

    let raw = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/gamemaster.json")).unwrap();
    let mut gm = GameMaster::parse(&raw, Rules::PvPoke).unwrap();
    let hangry = |p: &&mut crate::gamemaster::PokemonData| p.species_id == "morpeko_hangry";
    gm.pokemon.iter_mut().find(hangry).unwrap().released = true;
    let ids = ["minior_core", "phanpy", "morpeko_hangry"];
    let mut cfg = Config::new(1500, gm.cup_by_name("all").unwrap().clone());
    cfg.species = Some(ids.map(String::from).into());
    let moves = br#"[
        {"speciesId":"minior_core","moves":{"fastMoves":[{"moveId":"TAKE_DOWN"}],"chargedMoves":[{"moveId":"ACROBATICS"}]}},
        {"speciesId":"phanpy","moves":{"fastMoves":[{"moveId":"TACKLE"}],
            "chargedMoves":[{"moveId":"ROCK_SLIDE"},{"moveId":"BODY_SLAM"}]}},
        {"speciesId":"morpeko_hangry","moves":{"fastMoves":[{"moveId":"THUNDER_SHOCK"}],
            "chargedMoves":[{"moveId":"OUTRAGE"},{"moveId":"AURA_WHEEL_DARK"}]}}
    ]"#;
    cfg.ranking_data = Some(rankings(moves).unwrap());
    for workers in [1, 3] {
        let options = RunOptions {
            matrix: false,
            workers: NonZeroUsize::new(workers),
        };
        let result = run(&gm, &cfg, options).unwrap();
        let ratings = result.scenarios.iter().map(|s| {
            let rating = |id| s.entries.iter().find(|e| e.species_id == id);
            ids.map(|id| rating(id).unwrap().rating)
        });
        assert_eq!(
            ratings.collect::<Vec<_>>(),
            [
                [515, 583, 499],
                [431, 431, 636],
                [520, 589, 582],
                [523, 586, 583],
                [312, 366, 310]
            ],
            "{workers} workers"
        );
    }
}

/// A score that is right only when the powers have the precision of `Math.pow`: PvPoke gives Reuniclus 46.7, and a power
/// with an error in its last digit gives 46.6.
#[test]
fn the_powers_of_a_score_are_as_exact_as_the_reference() {
    use super::{Config, RunOptions, run};
    use crate::gamemaster::{GameMaster, Rules, rankings};

    let raw = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/gamemaster.json")).unwrap();
    let gm = GameMaster::parse(&raw, Rules::PvPoke).unwrap();
    let mut cfg = Config::new(10000, gm.cup_by_name("all").unwrap().clone());
    cfg.species = Some(vec!["reuniclus".into(), "tapu_bulu".into()]);
    let moves = br#"[
        {"speciesId":"reuniclus","moves":{"fastMoves":[{"moveId":"HIDDEN_POWER_WATER"}],
            "chargedMoves":[{"moveId":"THUNDER"},{"moveId":"PSYSHOCK"}]}},
        {"speciesId":"tapu_bulu","moves":{"fastMoves":[{"moveId":"BULLET_SEED"}],"chargedMoves":[{"moveId":"DAZZLING_GLEAM"}]}}
    ]"#;
    cfg.ranking_data = Some(rankings(moves).unwrap());
    let result = run(&gm, &cfg, RunOptions::default()).unwrap();
    let switches = result
        .scenarios
        .iter()
        .find(|s| s.slug == "switches")
        .unwrap();
    let scores = ["tapu_bulu", "reuniclus"].map(|id| {
        let entry = switches.entries.iter().find(|e| e.species_id == id);
        entry.unwrap().score
    });
    assert_eq!(scores, [Some(100.0), Some(46.7)]);
}
