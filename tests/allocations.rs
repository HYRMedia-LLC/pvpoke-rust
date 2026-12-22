use allocation_counter::measure;
use pvpoke_rust::battle::{Battle, scenario_energy};
use pvpoke_rust::gamemaster::{GameMaster, Rules};
use pvpoke_rust::pokemon::Pokemon;
use pvpoke_rust::ranker::{Config, MoveSelectMode, pokemon};

/// The battles of every scenario between the Pokemon, on one battle.
fn play(gm: &GameMaster, b: &mut Battle, pk: &mut [Pokemon]) -> usize {
    let mut battles = 0;
    for sc in &gm.ranking_scenarios {
        for i in 0..pk.len() {
            for j in 0..pk.len() {
                b.set_new_pokemon(pk, i, 0).expect("slot 0");
                b.set_new_pokemon(pk, j, 1).expect("slot 1");
                pk[i].set_shields(sc.shields[0]);
                pk[j].set_shields(sc.shields[1]);
                let (own, other) = scenario_energy(&pk[i], &pk[j], sc.energy);
                pk[i].start_energy = own;
                pk[j].start_energy = other;
                b.simulate(pk).expect("battle");
                battles += 1;
            }
        }
    }
    battles
}

/// After one pass, the buffers of a battle have their size and the same battles allocate nothing.
#[test]
fn a_warm_battle_does_not_allocate() {
    let bytes = include_bytes!("../data/gamemaster.json");
    let gm = GameMaster::parse(bytes, Rules::PvPoke).unwrap();
    let mut cfg = Config::new(1500, gm.cup_by_name("all").unwrap().clone());
    cfg.move_select_mode = MoveSelectMode::Auto;
    let every = pokemon(&gm, &cfg).unwrap();
    // A sample of the cup, and the Pokemon that change their form.
    let mut pk: Vec<Pokemon> = every
        .into_iter()
        .enumerate()
        .filter(|(i, p)| i % 60 == 0 || p.form_change.is_some())
        .map(|(_, p)| p)
        .collect();
    let mut b = Battle::new();
    play(&gm, &mut b, &mut pk);

    let counted = measure(|| drop(std::hint::black_box(Box::new(1u64))));
    assert_eq!(counted.count_total, 1, "the counter counts");
    let mut battles = 0;
    let warm = measure(|| battles = play(&gm, &mut b, &mut pk));
    assert!(battles >= 1000, "{battles} battles");
    assert_eq!(warm.count_total, 0, "{battles} warm battles allocate");
}
