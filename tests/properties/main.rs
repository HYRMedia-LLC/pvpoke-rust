//! Property tests of the shared rules, on generated inputs with fixed seeds.

mod alternates;
mod draws;
mod files;
mod ivs;
mod movesets;
mod names;
mod roster;

use std::sync::LazyLock;

use pvpoke_rust::gamemaster::{GameMaster, Rules};
use pvpoke_rust::pokemon::{Arena, Pokemon};

static GM: LazyLock<GameMaster> = LazyLock::new(|| {
    let json = include_bytes!("../../data/gamemaster.json");
    GameMaster::parse(json, Rules::PvPoke).expect("game master")
});

fn built(id: &str, arena: &Arena) -> Pokemon<'static> {
    let mut p = Pokemon::new(&GM, id, 0, arena).expect("species");
    p.initialize_at_cp(arena).expect("initialize");
    p
}
