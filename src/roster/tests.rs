//! Behavior tests of the list and the overrides.

use std::collections::HashSet;

use super::*;
use crate::gamemaster::{FilterType, OverrideEntry, overrides};
use crate::test_data::game_master as data_gm;

fn filter(filter_type: FilterType, values: &[&str]) -> Filter {
    Filter {
        filter_type,
        values: values.iter().map(|v| v.to_string()).collect(),
        numbers: Vec::new(),
        leagues: Vec::new(),
        include_shadows: false,
    }
}

fn ids(include: &[Filter], exclude: &[Filter], stat_product: bool) -> HashSet<String> {
    let gm = data_gm();
    let cup = gm.cup_by_name("all");
    let o = ListOptions {
        include,
        exclude,
        exclude_by_stat_product: stat_product,
        ..ListOptions::default()
    };
    let list = filtered_list(gm, &Arena::new(1500, 50.0), cup, &o).unwrap();
    list.into_iter().map(|p| p.species_id).collect()
}

#[test]
fn filters_count_matches() {
    use FilterType::*;
    // Two matching tag values satisfy two required filters; one match does not.
    let got = ids(
        &[
            filter(Type, &["fire"]),
            filter(Tag, &["starter", "shadoweligible"]),
        ],
        &[],
        false,
    );
    assert!(got.contains("swampert") && got.contains("charizard"));
    assert!(!got.contains("swampert_shadow") && !got.contains("registeel"));

    // An exclude by id also removes the Shadow form; an include by id does not add it unless asked.
    let got = ids(&[], &[filter(Id, &["swampert"])], true);
    assert!(
        !got.contains("swampert") && !got.contains("swampert_shadow") && got.contains("medicham")
    );
    let mut inc = filter(Id, &["swampert"]);
    let got = ids(std::slice::from_ref(&inc), &[], true);
    assert!(got.contains("swampert") && !got.contains("swampert_shadow"));
    inc.include_shadows = true;
    let got = ids(&[inc.clone()], &[], true);
    assert!(got.contains("swampert") && got.contains("swampert_shadow"));

    // An include by id beats the exclude filters.
    let got = ids(
        &[inc, filter(Type, &["dragon"])],
        &[filter(Type, &["water"])],
        true,
    );
    assert!(got.contains("swampert") && !got.contains("lanturn"));

    // A filter of another league lowers the requirement.
    let mut skip = filter(Type, &["fire"]);
    skip.leagues = vec![2500];
    assert!(ids(&[skip], &[], true).contains("swampert"));

    // An unknown filter type never matches.
    assert!(ids(&[filter(Other, &[])], &[], true).is_empty());
    assert!(!ids(&[], &[filter(Other, &[])], true).is_empty());

    // The stat product floor.
    let (with, without) = (ids(&[], &[], true), ids(&[], &[], false));
    assert!(
        without.len() > with.len() && !with.contains("caterpie") && without.contains("caterpie")
    );
}

#[test]
fn override_moveset_cases() {
    let gm = data_gm();
    let arena = Arena::new(1500, 50.0);
    let new = || {
        let mut p = Pokemon::new(gm, "swampert", 0, &arena).unwrap();
        p.initialize(true, &arena).unwrap();
        p
    };
    let entry = |charged: Option<Vec<&str>>, weight: Option<f64>| OverrideEntry {
        species_id: "swampert".into(),
        fast_move: None,
        fast_move_array: false,
        charged_moves: charged.map(|c| c.into_iter().map(String::from).collect()),
        extra_charged_moves: Vec::new(),
        weight,
        editor_score: None,
        editor_notes: None,
    };
    let sets = |entries: Vec<OverrideEntry>| {
        vec![OverrideSet {
            league: 1500,
            cup: "all".into(),
            pokemon: entries,
        }]
    };

    // A set of another league or cup changes nothing; the first entry wins.
    let mut p = new();
    let before = p.charged_moves;
    override_moveset(
        &mut p,
        2500,
        "all",
        &sets(vec![entry(None, Some(9.0))]),
        &arena,
    )
    .unwrap();
    override_moveset(
        &mut p,
        1500,
        "mega",
        &sets(vec![entry(None, Some(9.0))]),
        &arena,
    )
    .unwrap();
    assert_eq!((p.charged_moves, p.weight_modifier), (before, 1.0));
    let two = sets(vec![entry(None, Some(3.0)), entry(None, Some(4.0))]);
    override_moveset(&mut p, 1500, "all", &two, &arena).unwrap();
    assert_eq!(p.weight_modifier, 3.0);

    // One charged move clears slot 1; an empty list keeps slot 0 only; no list keeps both.
    let mut p = new();
    override_moveset(
        &mut p,
        1500,
        "all",
        &sets(vec![entry(Some(vec!["HYDRO_CANNON"]), None)]),
        &arena,
    )
    .unwrap();
    assert_eq!(p.charged_moves.len(), 1);
    assert_eq!(p.mv(p.charged_moves.get(0).unwrap()).id(), "HYDRO_CANNON");
    let mut p = new();
    let first = p.charged_moves.get(0);
    override_moveset(
        &mut p,
        1500,
        "all",
        &sets(vec![entry(Some(vec![]), None)]),
        &arena,
    )
    .unwrap();
    assert_eq!((p.charged_moves.len(), p.charged_moves.get(0)), (1, first));
    let mut p = new();
    override_moveset(&mut p, 1500, "all", &sets(vec![entry(None, None)]), &arena).unwrap();
    assert_eq!(p.charged_moves, before);
}

/// An override with a move id that the game master does not have is an error, and no move of the entry is selected.
/// "none" still clears a charged slot, and a known move outside the pools is still added.
#[test]
fn an_override_with_an_unknown_move_is_an_error() {
    let arena = Arena::new(1500, 50.0);
    let run = |json: &str| {
        let mut p = Pokemon::new(data_gm(), "swampert", 0, &arena).unwrap();
        p.initialize(true, &arena).unwrap();
        let set = OverrideSet {
            league: 1500,
            cup: "all".into(),
            pokemon: overrides(json.as_bytes()).unwrap(),
        };
        let before = (p.fast_move, p.charged_moves);
        let result = override_moveset(&mut p, 1500, "all", &[set], &arena);
        let unchanged = before == (p.fast_move, p.charged_moves);
        let charged = p.charged_moves.iter().flatten();
        let ids: Vec<_> = p
            .fast_move
            .into_iter()
            .chain(charged)
            .map(|m| p.mv(m).id())
            .collect();
        (result, unchanged, ids)
    };
    for json in [
        r#"[{"speciesId":"swampert","fastMove":"MUD_SHOTT"}]"#,
        r#"[{"speciesId":"swampert","fastMove":"none"}]"#,
        r#"[{"speciesId":"swampert","fastMove":"WATER_GUN","chargedMoves":["SURF","EARTHQUAKEE"]}]"#,
        r#"[{"speciesId":"swampert","chargedMoves":["SURF"],"extraChargedMoves":["EARTHQUAKEE"]}]"#,
    ] {
        let (result, unchanged, _) = run(json);
        assert_eq!(
            (result, unchanged),
            (Err(pokemon::Error::UnknownMove), true),
            "{json}"
        );
    }
    let known = r#"[{"speciesId":"swampert","fastMove":"VINE_WHIP","chargedMoves":["FRENZY_PLANT","none"]}]"#;
    let (result, _, ids) = run(known);
    assert_eq!((result, ids), (Ok(()), vec!["VINE_WHIP", "FRENZY_PLANT"]));
}
