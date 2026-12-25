//! The lists of names and the base id.

use pvpoke_rust::damage::{TYPE_NAMES, Type};
use pvpoke_rust::gamemaster::*;
use pvpoke_rust::ranker::{OVERALL_CATEGORIES, overall_path};

use crate::GM;

#[test]
fn names_follow_the_data() {
    assert_eq!(RANKING_CATEGORIES[1..6], OVERALL_CATEGORIES);
    assert!(
        TYPE_NAMES
            .iter()
            .zip(Type::ALL)
            .all(|(n, t)| *n == t.as_str())
    );
    assert!(GM.formats.iter().all(|f| LEAGUES.contains(&f.cp)));
    assert_eq!(
        ranking_path("all", "leads", 500),
        "rankings/all/leads/rankings-500.json"
    );
    assert_eq!(
        overall_path("all", 500),
        ranking_path("all", "overall", 500)
    );

    let mut cup = Cup {
        name: "a".to_string(),
        level_cap: Some(0.0),
        ranking_alias: Some(String::new()),
        ..Cup::default()
    };
    assert_eq!((cup.own_level_cap(), cup.ranking_cup()), (None, "a"));
    (cup.level_cap, cup.ranking_alias) = (Some(40.0), Some("b".to_string()));
    assert_eq!((cup.own_level_cap(), cup.ranking_cup()), (Some(40.0), "b"));
}

#[test]
fn a_base_id_has_no_shadow_part() {
    for p in &GM.pokemon {
        let base = base_id(&p.species_id);
        assert_eq!(base_id(&base), base);
        assert_eq!(p.species_id.ends_with("_shadow"), base != p.species_id);
    }
    assert_eq!(base_id("a_shadow_xs"), "a");
    assert_eq!(base_id("a_shadow_shadow"), "a_shadow");
}
