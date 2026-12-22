use pvpoke_rust::gamemaster::{GameMaster, Rules};
use pvpoke_rust::ranker::{Config, MoveSelectMode, pokemon_list};

#[test]
fn euic_duplicate_is_limited_to_its_cup() {
    let gm = GameMaster::parse(include_bytes!("../data/gamemaster.json")).unwrap();
    let roster = |name| {
        let mut config = Config::new(1500, gm.cup_by_name(name).unwrap().clone());
        config.move_select_mode = MoveSelectMode::Auto;
        pokemon_list(&gm, &config).unwrap()
    };
    let open = roster("all");
    assert!(open.iter().any(|id| id == "swalot"));
    assert!(!open.iter().any(|id| id == "swalotm"));
    assert!(roster("euic2027").iter().any(|id| id == "swalotm"));
}

#[test]
fn pvprank_rules_change_the_duplicate_and_the_blade_form() {
    use pvpoke_rust::pokemon::{Arena, Pokemon};

    let mut gm = GameMaster::parse(include_bytes!("../data/gamemaster.json")).unwrap();
    let blade = |gm: &GameMaster, cp| {
        let arena = Arena::new(cp, 50.0);
        let mut shield = Pokemon::new(gm, "aegislash_shield", 0, &arena).unwrap();
        shield.initialize_at_cp(&arena).unwrap();
        shield.form_stats("aegislash_blade", &arena).unwrap().level
    };
    assert_eq!([1500, 2500].map(|cp| blade(&gm, cp)), [22.0, 38.0]);
    gm.rules = Rules::PvPRank;
    assert_eq!([1500, 2500].map(|cp| blade(&gm, cp)), [22.0, 25.5]);

    let mut config = Config::new(2500, gm.cup_by_name("all").unwrap().clone());
    config.move_select_mode = MoveSelectMode::Auto;
    let list = pokemon_list(&gm, &config).unwrap();
    assert!(list.iter().any(|id| id == "swalotm"));
}

#[test]
fn species_selection_precedes_move_selection_and_keeps_cup_order() {
    use pvpoke_rust::gamemaster::rankings;
    use pvpoke_rust::ranker::{Error, RunOptions, run};

    let gm = GameMaster::parse(include_bytes!("../data/gamemaster.json")).unwrap();
    let mut cfg = Config::new(1500, gm.cup_by_name("all").unwrap().clone());
    // An invalid ranking outside the requested list must not select moves.
    cfg.ranking_data = Some(rankings(br#"[{"speciesId":"blastoise"}]"#).unwrap());
    cfg.species = Some(
        ["venusaur", "swalotm", "unknown", "charizard", "venusaur"]
            .map(String::from)
            .into(),
    );
    assert_eq!(pokemon_list(&gm, &cfg).unwrap(), ["charizard", "venusaur"]);

    cfg.cup.filter_targets = true;
    cfg.all_overall = Some(rankings(br#"[{"speciesId":"charizard","score":60}]"#).unwrap());
    let result = run(&gm, &cfg, RunOptions { matrix: true }).unwrap();
    let matrix = result.scenarios[0].matrix.as_ref().unwrap();
    assert_eq!(matrix.rows, ["charizard", "venusaur"]);
    assert_eq!(matrix.cols, ["venusaur"]);

    cfg.cup.name = "custom".into();
    cfg.exclude_low = Some(true);
    assert_eq!(pokemon_list(&gm, &cfg).unwrap(), ["venusaur"]);
    cfg.species = Some(vec![]);
    assert!(matches!(
        run(&gm, &cfg, RunOptions::default()),
        Err(Error::EmptyRanking)
    ));
}
