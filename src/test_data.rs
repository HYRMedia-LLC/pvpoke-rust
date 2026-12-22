//! The game master of the unit tests.

use std::sync::OnceLock;

use crate::gamemaster::{GameMaster, Rules};

/// data/gamemaster.json, loaded once.
pub(crate) fn game_master() -> &'static GameMaster {
    static GM: OnceLock<GameMaster> = OnceLock::new();
    GM.get_or_init(|| {
        GameMaster::parse(include_bytes!("../data/gamemaster.json"), Rules::PvPoke)
            .expect("parse data/gamemaster.json")
    })
}
