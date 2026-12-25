//! Property tests of the shared rules.

mod names;

use std::sync::LazyLock;

use pvpoke_rust::gamemaster::{GameMaster, Rules};

static GM: LazyLock<GameMaster> = LazyLock::new(|| {
    let json = include_bytes!("../../data/gamemaster.json");
    GameMaster::parse(json, Rules::PvPoke).expect("game master")
});
