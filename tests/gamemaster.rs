use pvpoke_rust::gamemaster::{GameMaster, Rules};
use pvpoke_rust::ranker::{Config, MoveSelectMode, pokemon_list};

#[test]
fn euic_duplicate_is_limited_to_its_cup() {
    let gm = GameMaster::parse(include_bytes!("../data/gamemaster.json"), Rules::PvPoke).unwrap();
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

/// With the PvPRank rules, Blade Form keeps the level of Shield Form, and its attack is the one of level 25.5. PvPoke
/// gives it another level.
#[test]
fn pvprank_rules_change_the_duplicate_and_the_blade_form() {
    use pvpoke_rust::pokemon::{Arena, Pokemon, cpm_by_level};

    let bytes = include_bytes!("../data/gamemaster.json");
    let gm = [Rules::PvPoke, Rules::PvPRank].map(|r| GameMaster::parse(bytes, r).unwrap());
    let levels = gm.each_ref().map(|gm| {
        let arena = Arena::new(2500, 50.0);
        let mut shield = Pokemon::new(gm, "aegislash_shield", 0, &arena).unwrap();
        shield.initialize_at_cp(&arena).unwrap();
        let blade = shield.form_stats("aegislash_blade", &arena).unwrap();
        let base = gm.pokemon_by_id("aegislash_blade").unwrap().base_stats.atk;
        let cpm = blade.atk / (base + f64::from(shield.ivs.atk));
        let attack_level = [25.5, 38.0]
            .into_iter()
            .find(|level| (cpm_by_level(*level).unwrap() - cpm).abs() < 1e-12);
        (shield.level, blade.level, attack_level)
    });
    assert_eq!(levels, [(50.0, 38.0, Some(38.0)), (50.0, 50.0, Some(25.5))]);

    let lists = gm.each_ref().map(|gm| {
        let mut config = Config::new(2500, gm.cup_by_name("all").unwrap().clone());
        config.move_select_mode = MoveSelectMode::Auto;
        pokemon_list(gm, &config).unwrap()
    });
    let listed = lists.map(|list| list.iter().any(|id| id == "swalotm"));
    assert_eq!(listed, [false, true]);
}

#[test]
fn species_selection_precedes_move_selection_and_keeps_cup_order() {
    use pvpoke_rust::gamemaster::rankings;
    use pvpoke_rust::ranker::{Error, RunOptions, run};

    let gm = GameMaster::parse(include_bytes!("../data/gamemaster.json"), Rules::PvPoke).unwrap();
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
    let result = run(
        &gm,
        &cfg,
        RunOptions {
            matrix: true,
            ..RunOptions::default()
        },
    )
    .unwrap();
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

#[test]
fn multi_attack_has_the_first_type_of_its_pokemon() {
    use pvpoke_rust::damage::Type;
    use pvpoke_rust::pokemon::{Arena, MoveSlot, Pokemon, initialize_move, select_move};
    use serde_json::{Value, json};

    let mut data: Value =
        serde_json::from_slice(include_bytes!("../data/gamemaster.json")).unwrap();
    let moves = data["moves"].as_array_mut().unwrap();
    moves.retain(|m| m["moveId"] != "MULTI_ATTACK");
    moves.push(json!({
        "moveId": "MULTI_ATTACK", "name": "Multi-Attack", "type": "normal", "power": 75,
        "energy": 40, "energyGain": 0, "cooldown": 500, "turns": 1,
    }));
    for species in ["silvally_fire", "silvally_water"] {
        let entry = data["pokemon"].as_array_mut().unwrap();
        let entry = entry.iter_mut().find(|p| p["speciesId"] == species);
        entry.unwrap()["chargedMoves"] = json!(["MULTI_ATTACK"]);
    }
    let gm = GameMaster::parse(&serde_json::to_vec(&data).unwrap(), Rules::PvPoke).unwrap();
    let arena = Arena::new(1500, 50.0);
    let multi_attack = |species: &str| {
        let mut p = Pokemon::new(&gm, species, 0, &arena).unwrap();
        p.initialize_at_cp(&arena).unwrap();
        select_move(&mut p, MoveSlot::Charged, "MULTI_ATTACK", 0, false, &arena).unwrap();
        let id = p.charged_moves.get(0).unwrap();
        initialize_move(&mut p, id, &arena);
        let m = &p.moves[id.index()];
        (m.move_type(), m.damage)
    };
    // Power 75 with the same type attack bonus.
    assert_eq!(multi_attack("silvally_fire"), (Type::Fire, 90));
    assert_eq!(multi_attack("silvally_water"), (Type::Water, 90));
    // PvPoke changes only the moves of the species. A custom Multi-Attack stays Normal.
    assert_eq!(multi_attack("charizard"), (Type::Normal, 75));
}

/// A battle divides by the cooldown of a fast move, so the game master must give one. A charged move has no use for it.
#[test]
fn a_fast_move_needs_a_positive_cooldown() {
    use pvpoke_rust::gamemaster::Error;
    use serde_json::{Value, json};

    let data: Value = serde_json::from_slice(include_bytes!("../data/gamemaster.json")).unwrap();
    let parse = |id: &str, cooldown: Option<i32>| {
        let mut data = data.clone();
        let moves = data["moves"].as_array_mut().unwrap();
        let entry = moves.iter_mut().find(|m| m["moveId"] == id).unwrap();
        match cooldown {
            Some(ms) => entry["cooldown"] = json!(ms),
            None => drop(entry.as_object_mut().unwrap().remove("cooldown")),
        }
        match GameMaster::parse(&serde_json::to_vec(&data).unwrap(), Rules::PvPoke) {
            Ok(_) => Vec::new(),
            Err(Error::Invalid(problems)) => problems,
            Err(e) => panic!("{e}"),
        }
    };
    let problem = |ms| format!("move VINE_WHIP: a fast move needs a positive cooldown, not {ms}");
    assert_eq!(parse("VINE_WHIP", None), [problem(0)]);
    assert_eq!(parse("VINE_WHIP", Some(-500)), [problem(-500)]);
    assert!(parse("VINE_WHIP", Some(500)).is_empty());
    assert!(parse("FRENZY_PLANT", None).is_empty());
}

/// A ranking lists the moves of an override, so an id that no battle can use must stop the run.
#[test]
fn a_ranking_does_not_list_an_unknown_override_move() {
    use pvpoke_rust::gamemaster::{OverrideSet, overrides};
    use pvpoke_rust::ranker::{RunOptions, run};

    let gm = GameMaster::parse(include_bytes!("../data/gamemaster.json"), Rules::PvPoke).unwrap();
    let moveset = |fast: &str| {
        let mut cfg = Config::new(1500, gm.cup_by_name("all").unwrap().clone());
        cfg.ranking_data = Some(Vec::new());
        cfg.species = Some(["swampert", "venusaur"].map(String::from).into());
        let json = format!(r#"[{{"speciesId":"swampert","fastMove":"{fast}"}}]"#);
        cfg.overrides = vec![OverrideSet {
            league: 1500,
            cup: "all".into(),
            pokemon: overrides(json.as_bytes()).unwrap(),
        }];
        let result = run(&gm, &cfg, RunOptions::default()).map_err(|e| e.to_string())?;
        let rows = &result.scenarios[0].entries;
        let row = rows.iter().find(|e| e.species_id == "swampert").unwrap();
        Ok::<_, String>(row.moveset.ids[0].clone())
    };
    assert_eq!(moveset("WATER_GUN").as_deref(), Ok("WATER_GUN"));
    let error = moveset("MUD_SHOTT").unwrap_err();
    assert!(error.contains("override swampert"), "{error}");
}

/// The engine reads an unknown value with no error and then ignores it. New data must not have one.
#[test]
fn the_engine_knows_the_filters_and_the_form_changes_of_the_data() {
    use pvpoke_rust::gamemaster::{FilterType, FormChangeEffect, Trigger};

    let gm = GameMaster::parse(include_bytes!("../data/gamemaster.json"), Rules::PvPoke).unwrap();
    for cup in &gm.cups {
        for f in cup.include.iter().chain(&cup.exclude) {
            assert_ne!(f.filter_type, FilterType::Other, "cup {}", cup.name);
        }
    }
    for p in &gm.pokemon {
        if let Some(change) = &p.form_change {
            // A busted Mimikyu has the trigger `none`: it never changes again.
            let no_trigger = p.species_id == "mimikyu_busted";
            assert_eq!(
                change.trigger == Trigger::Other,
                no_trigger,
                "{}",
                p.species_id
            );
            assert_ne!(
                change.effect,
                Some(FormChangeEffect::Other),
                "{}",
                p.species_id
            );
        }
    }
}

/// PvPoke compares the values of a dex filter as numbers, also when they are text.
#[test]
fn a_dex_filter_reads_text_as_numbers() {
    use pvpoke_rust::gamemaster::Filter;

    let filter = |values: &str| -> Filter {
        serde_json::from_str(&format!(r#"{{"filterType":"dex","values":{values}}}"#)).unwrap()
    };
    assert_eq!(
        filter(r#"["1", 151, 252, "386"]"#),
        filter("[1, 151, 252, 386]")
    );
    let bad = filter(r#"["x", 151, 252, 386]"#);
    assert!(bad.numbers[0].is_nan());
    assert_eq!(bad.numbers[1..], [151.0, 252.0, 386.0]);
}
