//! The movesets of a custom cup.

use crate::gamemaster::{OverrideEntry, RankingEntry, overrides, rankings};
use crate::ranker::{CUSTOM_CUP, RunOptions, custom_config, page_scenario, run};
use crate::test_data::game_master as data_gm;

const ALL: &str = r#"[
    {"speciesId":"charizard","moveset":["FIRE_SPIN","BLAST_BURN","DRAGON_CLAW"],
     "moves":{"fastMoves":[{"moveId":"FIRE_SPIN"}],"chargedMoves":[{"moveId":"BLAST_BURN"},{"moveId":"DRAGON_CLAW"}]}},
    {"speciesId":"venusaur","moveset":["VINE_WHIP","FRENZY_PLANT","SLUDGE_BOMB"],
     "moves":{"fastMoves":[{"moveId":"VINE_WHIP"}],"chargedMoves":[{"moveId":"FRENZY_PLANT"},{"moveId":"SLUDGE_BOMB"}]}}
]"#;
/// No moveset here is the one that the ranker selects without a ranking.
const MEGA: &str = r#"[
    {"speciesId":"charizard_mega_y","moveset":["EMBER","FIRE_BLAST","AIR_CUTTER"],
     "moves":{"fastMoves":[{"moveId":"EMBER"}],"chargedMoves":[{"moveId":"FIRE_BLAST"},{"moveId":"AIR_CUTTER"}]}},
    {"speciesId":"charizard","moveset":["EMBER","FLAMETHROWER","OVERHEAT"],
     "moves":{"fastMoves":[{"moveId":"EMBER"}],"chargedMoves":[{"moveId":"FLAMETHROWER"},{"moveId":"OVERHEAT"}]}}
]"#;

/// The moves of Charizard, Mega Charizard Y and Venusaur in a custom cup at CP 10000.
fn movesets(mega: Option<&str>, own: Vec<OverrideEntry>) -> [String; 3] {
    let gm = data_gm();
    let entries = |json: &str| -> Vec<RankingEntry> { rankings(json.as_bytes()).unwrap() };
    let mut cfg = custom_config(
        gm.cup_by_name(CUSTOM_CUP).unwrap().clone(),
        10000,
        Some(entries(ALL)),
        mega.map(entries),
        own,
    );
    assert_eq!(
        cfg.all_overall,
        Some(entries(ALL)),
        "the low-performer list"
    );
    let ids = ["charizard", "charizard_mega_y", "venusaur"];
    cfg.species = Some(ids.map(String::from).into());
    cfg.scenarios = Some(vec![page_scenario()]);
    let result = run(gm, &cfg, RunOptions::default()).unwrap();
    let rows = &result.scenarios[0].entries;
    ids.map(|id| {
        let row = rows.iter().find(|e| e.species_id == id).unwrap();
        row.moveset.ids.join(" ")
    })
}

/// PvPoke's "all" cup has no Megas. A species that its ranking does not have plays the moveset of the "mega"
/// ranking, and a species in both keeps the one of "all". Without a "mega" ranking the ranker selects the moves.
#[test]
fn a_custom_cup_takes_the_movesets_of_megas_from_the_mega_ranking() {
    let charizard = "FIRE_SPIN BLAST_BURN DRAGON_CLAW";
    let venusaur = "VINE_WHIP FRENZY_PLANT SLUDGE_BOMB";
    let published = "EMBER FIRE_BLAST AIR_CUTTER";
    assert_eq!(
        movesets(Some(MEGA), vec![]),
        [charizard, published, venusaur]
    );

    let selected = movesets(None, vec![]);
    assert_ne!(selected[1], published);
    assert_eq!([&selected[0], &selected[2]], [charizard, venusaur]);
}

/// An override of the caller comes before both rankings.
#[test]
fn an_override_of_the_caller_replaces_the_moveset_of_the_mega_ranking() {
    let own = br#"[{"speciesId":"charizard_mega_y","fastMove":"WING_ATTACK","chargedMoves":["BLAST_BURN","DRAGON_CLAW"]}]"#;
    let rows = movesets(Some(MEGA), overrides(own).unwrap());
    assert_eq!(rows[1], "WING_ATTACK BLAST_BURN DRAGON_CLAW");
}
