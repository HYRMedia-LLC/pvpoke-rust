//! Measure the ranker with the game master in memory.
//! Run with `cargo run --locked --release --example benchmark`.

use std::hint::black_box;
use std::time::Instant;

use pvpoke_rust::gamemaster::{GameMaster, Rules};
use pvpoke_rust::ranker::{self, Config, RunOptions};

fn measure(gm: &GameMaster, config: &Config, samples: usize) -> Result<(), ranker::Error> {
    let mut times = Vec::with_capacity(samples);
    for i in 0..samples {
        let start = Instant::now();
        let result = black_box(ranker::run(
            gm,
            config,
            RunOptions {
                matrix: true,
                ..RunOptions::default()
            },
        )?);
        times.push(start.elapsed());
        if i == 0 {
            println!(
                "Species {} | Scenarios {} | Battles {}",
                result.scenarios[0].entries.len(),
                result.scenarios.len(),
                result.real_cells
            );
        }
    }
    times.sort_unstable();
    println!("Median of {samples} runs is {:?}", times[samples / 2]);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let gm = GameMaster::parse(include_bytes!("../data/gamemaster.json"), Rules::PvPoke)?;
    let cup = gm.cup_by_name("all").ok_or("missing all cup")?;
    let mut full = Config::new(1500, cup.clone());
    full.ranking_data = Some(Vec::new());

    let mut pair = full.clone();
    pair.species = Some(vec!["venusaur".into(), "charizard".into()]);
    let closers = gm
        .ranking_scenarios
        .iter()
        .find(|s| s.slug == "closers")
        .ok_or("missing closers scenario")?;
    pair.scenarios = Some(vec![closers.clone()]);

    measure(&gm, &pair, 101)?;
    measure(&gm, &full, 3)?;
    Ok(())
}
