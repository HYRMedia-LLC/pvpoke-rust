//! Simulate a Great League battle and rank the same two Pokémon without shields.

use pvpoke_rust::battle::Battle;
use pvpoke_rust::gamemaster::{GameMaster, Rules};
use pvpoke_rust::pokemon::{Arena, Pokemon};
use pvpoke_rust::ranker::{self, Config, RunOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let gm = GameMaster::parse(include_bytes!("../data/gamemaster.json"), Rules::PvPoke)?;
    let cup = gm.cup_by_name("all").ok_or("missing all cup")?;
    let closers = gm
        .ranking_scenarios
        .iter()
        .find(|scenario| scenario.slug == "closers")
        .ok_or("missing closers scenario")?;
    println!(
        "Loaded {} species and {} moves",
        gm.pokemon.len(),
        gm.moves.len()
    );

    let mut battle = Battle::new();
    let arena = Arena::new(battle.cp, battle.level_cap);
    let mut pair = [
        Pokemon::new(&gm, "venusaur", 0, &arena)?,
        Pokemon::new(&gm, "charizard", 1, &arena)?,
    ];
    for slot in 0..pair.len() {
        pair[slot].initialize_at_cp(&arena)?;
        battle.set_new_pokemon(&mut pair, slot, slot)?;
    }
    battle.simulate(&mut pair)?;
    let winner = battle.winner().slot.ok_or("unexpected tie")?;
    assert_eq!(pair[winner].species_id, "charizard");
    assert_eq!(pair[0].hp, 0);
    assert!(pair[winner].hp > 0);
    println!(
        "{} won with {} HP",
        pair[winner].species_name, pair[winner].hp
    );

    let mut config = Config::new(arena.cp, cup.clone());
    config.species = Some(pair.iter().map(|p| p.species_id.clone()).collect());
    config.scenarios = Some(vec![closers.clone()]);
    // An empty ranking selects moves using YAWN as a baseline, then plays the battles.
    config.ranking_data = Some(Vec::new());
    let result = ranker::run(&gm, &config, RunOptions::default())?;
    let scenario = &result.scenarios[0];
    let entries = &scenario.entries;
    assert_eq!(entries.len(), pair.len());
    assert_eq!(entries[0].species_id, pair[winner].species_id);
    assert_eq!(entries[1].species_id, pair[0].species_id);
    assert!(entries[0].rating > entries[1].rating);
    for (i, entry) in entries.iter().enumerate() {
        println!(
            "{} #{} {} ({})",
            scenario.slug,
            i + 1,
            entry.species_name,
            entry.rating
        );
    }
    Ok(())
}
