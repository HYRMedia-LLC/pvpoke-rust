use pvpoke_rust::gamemaster::GameMaster;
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
