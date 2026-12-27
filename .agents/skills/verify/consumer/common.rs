//! The parts that both programs use.

use std::fmt::Write;
use std::fs;
use std::path::Path;

use pvpoke_rust::battle::Battle;
use pvpoke_rust::gamemaster::{GameMaster, Rules, rankings};
use pvpoke_rust::pokemon::{self, Arena, Pokemon};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The number of spreads for each species in `ivs.txt`.
pub const SPREADS: usize = 3;

pub fn game_master(data: &Path) -> Result<GameMaster> {
    let bytes = fs::read(data.join("gamemaster.json"))?;
    Ok(GameMaster::parse(&bytes, Rules::PvPoke)?)
}

pub fn parse_format(format: &str) -> Result<(&str, i32)> {
    let (cup, cp) = format.split_once('/').ok_or("a format is <cup>/<cp>")?;
    Ok((cup, cp.parse()?))
}

/// Battles between the first 80 species of the Great League ranking, with 0, 1 and 2 shields. `select` gives a
/// Pokemon its moves.
pub fn battle_lines(
    gm: &GameMaster,
    data: &Path,
    select: impl Fn(&mut Pokemon, &str, &[String], &Arena) -> std::result::Result<(), pokemon::Error>,
) -> Result<String> {
    let bytes = fs::read(data.join("rankings/all/overall/rankings-1500.json"))?;
    let mut ranked = rankings(&bytes)?;
    ranked.truncate(80);
    let mut battle = Battle::new();
    let arena = Arena::new(battle.cp, battle.level_cap);
    let mut text = String::new();
    for a in &ranked {
        for b in &ranked {
            for shields in 0..3 {
                let mut pair = [
                    Pokemon::new(gm, &a.species_id, 0, &arena)?,
                    Pokemon::new(gm, &b.species_id, 1, &arena)?,
                ];
                for (slot, row) in [a, b].into_iter().enumerate() {
                    pair[slot].initialize_at_cp(&arena)?;
                    let (fast, charged) = row.moveset.split_first().ok_or("no moveset")?;
                    let charged = &charged[..charged.len().min(2)];
                    select(&mut pair[slot], fast, charged, &arena)?;
                    pair[slot].set_shields(shields);
                    battle.set_new_pokemon(&mut pair, slot, slot)?;
                }
                battle.simulate(&mut pair)?;
                writeln!(
                    text,
                    "{} {} shields {shields}: winner {:?}, HP {} {}, energy {} {}, ratings {:?}, turns {}",
                    a.species_id,
                    b.species_id,
                    battle.winner().slot,
                    pair[0].hp,
                    pair[1].hp,
                    pair[0].energy,
                    pair[1].energy,
                    battle.battle_ratings(),
                    battle.turns(),
                )?;
            }
        }
    }
    Ok(text)
}
