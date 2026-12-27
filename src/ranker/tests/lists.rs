//! The Pokemon list and the targets of a run, and the files that a run reads.

use crate::gamemaster::{Cup, GameMaster, rankings};
use crate::ranker::{
    Config, Error, MoveSelectMode, RunOptions, Setup, lists, overall_path, run, sources_config,
};
use crate::test_data::game_master as data_gm;

fn cup(json: &str) -> Cup {
    serde_json::from_str(json).expect("cup")
}

fn ids_cup(name: &str, ids: &[&str], extra: &str) -> Cup {
    let ids = serde_json::to_string(ids).unwrap();
    cup(&format!(
        r#"{{"name":"{name}","include":[{{"filterType":"id","values":{ids}}}],"exclude":[]{extra}}}"#
    ))
}

/// The species of the Pokemon list and of the targets of a run of cfg.
fn lists_of(gm: &GameMaster, cfg: &Config) -> (Vec<String>, Vec<String>) {
    let setup = Setup::new(gm, cfg).expect("setup");
    let l = lists::build(gm, &setup, cfg).expect("lists");
    let ids = |k: &mut dyn Iterator<Item = usize>| -> Vec<String> {
        k.map(|i| l.list[i].species_id.clone()).collect()
    };
    (
        ids(&mut (0..l.list.len())),
        ids(&mut l.targets.iter().copied()),
    )
}

/// A gamemaster with a cup appended (a run of a named cup finds it by name).
fn with_cup(c: &Cup) -> GameMaster {
    let mut gm = data_gm().clone();
    gm.cups.push(c.clone());
    gm
}

/// `Config::species` keeps only its species in the Pokemon list and the targets; an empty list, or ids of no
/// eligible Pokemon, rank nothing.
#[test]
fn config_species() {
    let gm = data_gm();
    let mut cfg = Config::new(500, gm.cup_by_name("all").unwrap().clone());
    cfg.ranking_data = Some(vec![]); // every species selects its moves by auto_select_moves
    let (all, _) = lists_of(gm, &cfg);
    assert!(
        all.len() >= 4,
        "the all cup at 500 has {} Pokemon",
        all.len()
    );
    let ids = vec![
        all[0].clone(),
        all[all.len() / 2].clone(),
        all[all.len() - 1].clone(),
    ];
    cfg.species = Some(ids.clone());
    assert_eq!(lists_of(gm, &cfg), (ids.clone(), ids.clone()));
    let res = run(gm, &cfg, RunOptions::default()).unwrap();
    for sr in &res.scenarios {
        let got: Vec<&str> = sr.entries.iter().map(|e| e.species_id.as_str()).collect();
        assert_eq!(got.len(), ids.len(), "{}", sr.slug);
        assert!(
            got.iter().all(|id| ids.iter().any(|x| x == id)),
            "{}: {got:?}",
            sr.slug
        );
    }
    for none in [vec![], vec!["not_a_species".to_string()]] {
        cfg.species = Some(none.clone());
        let r = run(gm, &cfg, RunOptions::default());
        assert!(matches!(r, Err(Error::EmptyRanking)), "species {none:?}");
    }
}

/// With excludeLowPokemon and the "all" overall file, force mode leaves the Pokemon with a score below 70 out
/// of the targets, and out of the Pokemon list too for a custom cup; auto mode culls nothing.
#[test]
fn cull_low_performers() {
    let high = ["azumarill", "medicham", "registeel"];
    let low = ["charizard", "swampert"];
    let ids = [&high[..], &low].concat();
    let entries: Vec<_> = high
        .map(|id| (id, 70.0))
        .into_iter()
        .chain(low.map(|id| (id, 69.9)))
        .map(|(id, score)| serde_json::json!({"speciesId": id, "score": score}))
        .collect();
    let data = rankings(&serde_json::to_vec(&entries).unwrap()).unwrap();

    let lists = |name: &str, mode: MoveSelectMode| {
        let c = ids_cup(name, &ids, r#","excludeLowPokemon":true"#);
        let mut cfg = Config::new(1500, c.clone());
        cfg.all_overall = Some(data.clone());
        cfg.move_select_mode = mode;
        cfg.ranking_data = Some(vec![]);
        lists_of(&with_cup(&c), &cfg)
    };
    let all_in =
        |list: &[String], want: &[&str]| want.iter().all(|id| list.iter().any(|x| x == id));
    let none_in =
        |list: &[String], want: &[&str]| !want.iter().any(|id| list.iter().any(|x| x == id));

    let (list, targets) = lists("custom", MoveSelectMode::Force);
    assert!(
        all_in(&list, &high) && none_in(&list, &low),
        "custom, force: list {list:?}"
    );
    assert!(
        all_in(&targets, &high) && none_in(&targets, &low),
        "custom, force: targets {targets:?}"
    );
    let (list, targets) = lists("cull-named", MoveSelectMode::Force);
    assert!(all_in(&list, &ids), "named, force: list {list:?}");
    assert!(
        all_in(&targets, &high) && none_in(&targets, &low),
        "named, force: targets {targets:?}"
    );
    let (list, targets) = lists("custom", MoveSelectMode::Auto);
    assert!(
        all_in(&list, &ids) && all_in(&targets, &ids),
        "custom, auto: {list:?} {targets:?}"
    );
}

/// A cup with the "all" alias reads the all overall file as its ranking data, and a cup or a CP without a file is
/// an error.
#[test]
fn sources_config_inputs() {
    let gm = data_gm();
    let all = overall_path("all", 1500);
    let mut read = |path: &str| {
        Ok((path == all).then(|| br#"[{"speciesId":"azumarill","score":90}]"#.to_vec()))
    };
    let cfg = sources_config(gm, "all", 1500, &mut read).unwrap();
    assert_eq!(cfg.all_overall.as_ref().map(Vec::len), Some(1));
    assert_eq!(cfg.all_overall, cfg.ranking_data);

    let r = sources_config(gm, "nope", 1500, &mut read);
    assert!(matches!(r, Err(Error::UnknownCup(_))));
    let r = sources_config(gm, "little", 500, &mut read);
    assert!(matches!(r, Err(Error::NoRankingData(_))));
    let r = sources_config(gm, "all", 2500, &mut read);
    assert!(matches!(r, Err(Error::NoRankingData(_))));
}

/// A cup that leaves out low performers needs the all overall file at the CPs where PvPoke reads it: without the file,
/// each low performer stays in the targets. A cup that keeps them does not need it.
#[test]
fn sources_config_needs_the_low_performers() {
    let gm = data_gm();
    let config = |cup: &str, has_all: bool| {
        let (own, all) = (overall_path(cup, 1500), overall_path("all", 1500));
        let mut read = |path: &str| {
            Ok((path == own || has_all && path == all)
                .then(|| br#"[{"speciesId":"azumarill","score":60}]"#.to_vec()))
        };
        sources_config(gm, cup, 1500, &mut read)
    };
    let all = overall_path("all", 1500);
    let r = config("mega", false);
    assert!(matches!(&r, Err(Error::NoRankingData(path)) if *path == all));
    assert_eq!(
        config("mega", true).unwrap().all_overall.map(|l| l.len()),
        Some(1)
    );
    assert!(!gm.cup_by_name("mountain").unwrap().exclude_low_pokemon);
    assert!(config("mountain", false).unwrap().all_overall.is_none());
}
