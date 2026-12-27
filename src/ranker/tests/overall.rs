//! The overall ranking.

use crate::gamemaster::{OverrideSet, overrides};
use crate::ranker::overall::overall_score;
use crate::ranker::{
    Config, Error, MovesOut, Moveset, OVERALL_CATEGORIES, RankEntry, RunResult, ScenarioResult,
    Setup, build_overall, build_overall_from,
};
use crate::test_data::game_master as data_gm;

fn entry<'gm>(id: &str, moveset: &[&str]) -> RankEntry<'gm> {
    RankEntry {
        species_id: id.into(),
        species_name: "N".into(),
        rating: 500,
        matchups: vec![],
        counters: vec![],
        moves: MovesOut::default(),
        moveset: Moveset {
            ids: moveset.iter().map(|s| s.to_string()).collect(),
            fast_array: false,
        },
        score: Some(50.0),
    }
}

/// The inputs that `build_overall` rejects: an unknown cup, an unknown species, a moveset move that is in no
/// pool and not in the gamemaster, and categories of different lengths. The override file rejects an editor
/// score that is not a number and editor notes that are not a string.
#[test]
fn build_overall_errors() {
    let gm = data_gm();
    let run = |cup: &str, e: &[RankEntry], second: usize| {
        let short = &e[..second];
        build_overall(gm, cup, 1500, [e, short, e, e, e], &[]).map(|_| ())
    };
    let ok = [entry("medicham", &["COUNTER", "PSYCHIC", "none"])];
    assert!(run("all", &ok, 1).is_ok());
    assert!(matches!(run("nope", &ok, 1), Err(Error::UnknownCup(_))));
    assert!(matches!(
        run("all", &ok, 0),
        Err(Error::OverallLength("closers", 0, 1))
    ));
    let r = run("all", &[entry("nope", &[])], 1);
    assert!(matches!(r, Err(Error::OverallSpecies(_))), "{r:?}");
    let r = run("all", &[entry("medicham", &["COUNTER", "NOPE_MOVE"])], 1);
    assert!(matches!(r, Err(Error::OverallMove(_))), "{r:?}");

    for bad in [
        r#"[{"speciesId":"medicham","editorScore":"90"}]"#,
        r#"[{"speciesId":"medicham","editorScore":90,"editorNotes":5}]"#,
    ] {
        assert!(overrides(bad.as_bytes()).is_err(), "{bad}");
    }
}

/// The editor score of the last override set of the cup and CP blends into the overall score, and its notes
/// are written; a score of 0 does not blend.
#[test]
fn overall_editor_score() {
    let gm = data_gm();
    let e = [entry("medicham", &["COUNTER", "PSYCHIC", "none"])];
    let set = |score: f64, notes: &str| OverrideSet {
        league: 1500,
        cup: "all".into(),
        pokemon: overrides(
            format!(
                r#"[{{"speciesId":"medicham","editorScore":{score},"editorNotes":"{notes}"}}]"#
            )
            .as_bytes(),
        )
        .unwrap(),
    };
    let plain = build_overall(gm, "all", 1500, [&e; 5], &[])
        .unwrap()
        .overall[0]
        .score;
    let ov = build_overall(gm, "all", 1500, [&e; 5], &[set(0.0, "x"), set(90.0, "n")]).unwrap();
    let row = &ov.overall[0];
    let raw = overall_score([50.0; 5], ov.consistency[0].score);
    assert_eq!(
        row.score,
        ((raw * 0.25 + 90.0 * 0.75) * 10.0).floor() / 10.0
    );
    assert_ne!(row.score, plain);
    assert_eq!(
        (row.editor_score, row.editor_notes.as_deref()),
        (Some(90.0), Some("n"))
    );
    let ov = build_overall(gm, "all", 1500, [&e; 5], &[set(0.0, "")]).unwrap();
    assert_eq!(
        (ov.overall[0].score, ov.overall[0].editor_score),
        (plain, None)
    );
    assert_eq!(ov.overall[0].editor_notes, None);
}

/// The overall ranking needs the five scenario rankings.
#[test]
fn build_overall_from_needs_five_scenarios() {
    let gm = data_gm();
    let cfg = Config::new(1500, gm.cup_by_name("all").unwrap().clone());
    let sc = |slug: &str| ScenarioResult {
        slug: slug.into(),
        entries: vec![],
        matrix: None,
    };
    let res = RunResult {
        scenarios: vec![sc("leads"), sc("closers")],
        ..RunResult::default()
    };
    assert!(matches!(
        build_overall_from(gm, &cfg, &res),
        Err(Error::PipelineScenarios)
    ));
}

/// The overall rows find the cup by its name in the gamemaster, as PvPoke's RankerOverall.js does. The level cap of a
/// custom cup object applies to its battles only.
#[test]
fn overall_rows_read_the_level_cap_of_the_gamemaster_cup() {
    let gm = data_gm();
    let e = [entry("medicham", &["COUNTER", "PSYCHIC", "none"])];
    let run = RunResult {
        scenarios: (OVERALL_CATEGORIES.iter())
            .map(|slug| ScenarioResult {
                slug: slug.to_string(),
                entries: e.to_vec(),
                matrix: None,
            })
            .collect(),
        ..RunResult::default()
    };
    let product = |cup: &str| {
        let mut cup = gm.cup_by_name(cup).unwrap().clone();
        cup.level_cap = Some(40.0);
        let mut cfg = Config::new(1500, cup);
        cfg.ranking_data = Some(vec![]);
        assert_eq!(Setup::new(gm, &cfg).unwrap().level_cap, 40.0);
        let result = build_overall_from(gm, &cfg, &run).unwrap();
        result.overall[0].stats.product
    };
    assert_eq!((product("custom"), product("classic")), (2103, 1901));
}
