//! Behavior tests of the battle.

mod policy;
mod realtime;

use super::usemove::use_move;
use super::*;
use crate::gamemaster::GameMaster;
use crate::pokemon::{MoveSlot, select_move};
use crate::test_data::game_master as gm;

pub(super) fn great() -> Arena {
    Arena::new(1500, 50.0)
}

/// A Pokemon at its Great League defaults, with a fast move and charged moves when given ("none" clears slot 1).
fn poke(id: &str, fast: &str, charged: &[&str]) -> Pokemon<'static> {
    poke_of(gm(), id, fast, charged)
}

/// `poke` on the gamemaster gm.
fn poke_of(gm: &'static GameMaster, id: &str, fast: &str, charged: &[&str]) -> Pokemon<'static> {
    let a = great();
    let mut p = Pokemon::new(gm, id, 0, &a).expect("new");
    p.initialize(true, &a).expect("initialize");
    if !fast.is_empty() {
        select_move(&mut p, MoveSlot::Fast, fast, 0, false, &a).expect("fast move");
    }
    for (i, m) in charged.iter().enumerate() {
        select_move(&mut p, MoveSlot::Charged, m, i, false, &a).expect("charged move");
    }
    p
}

/// A battle with list Pokemon 0 in slot 0 and 1 in slot 1.
fn set(pk: &mut [Pokemon], shields: [i32; 2]) -> Battle {
    let mut b = Battle::new();
    b.set_new_pokemon(pk, 0, 0).expect("slot 0");
    b.set_new_pokemon(pk, 1, 1).expect("slot 1");
    pk[0].set_shields(shields[0]);
    pk[1].set_shields(shields[1]);
    b
}

fn charged_id(p: &Pokemon<'static>, slot: usize) -> &'static str {
    p.mv(p.charged_moves.get(slot).expect("charged slot")).id()
}

/// Uses the charged move of slot 0 of list Pokemon a against d with just enough energy.
fn throw_charged(b: &mut Battle, pk: &mut [Pokemon], a: usize, d: usize) {
    let m = pk[a].charged_moves.get(0).expect("charged move");
    pk[a].energy = pk[a].mv(m).energy();
    use_move(b, pk, a, d, m, &mut NoObserver).expect("use move");
}

/// Records the actions and the slot states of a battle.
#[derive(Default)]
struct Record {
    actions: Vec<Action>,
    shields: Vec<[i32; 2]>,
    hp: Vec<[i32; 2]>,
}

impl Observer for Record {
    fn action(&mut self, a: &Action) {
        self.actions.push(*a);
    }

    fn step(&mut self, _turn: i32, _time: i32, a: &Pokemon, b: &Pokemon) {
        self.shields.push([a.shields, b.shields]);
        self.hp.push([a.hp, b.hp]);
    }
}

// A battle needs both slots; the start resets each Pokemon to its start values, which become the
// starting values, and charged move priority applies for different attack stats.
#[test]
fn start_resets_to_the_start_values() {
    let mut pk = vec![poke("medicham", "", &[]), poke("azumarill", "", &[])];
    let mut b = Battle::new();
    assert_eq!(b.simulate(&mut pk), Err(Error::NoPokemon));

    b.set_new_pokemon(&mut pk, 0, 0).unwrap();
    b.set_new_pokemon(&mut pk, 1, 1).unwrap();
    pk[0].start_hp = 50;
    pk[0].hp = 10;
    pk[1].start_energy = 30;
    pk[1].energy = 0;
    assert_eq!(b.turns(), 0);
    b.start_simulated(&mut pk).unwrap();
    assert_eq!((b.turns(), pk[0].hp, pk[1].energy), (1, 50, 30));
    let sv = b.starting_values();
    assert_eq!((sv[0].hp, sv[1].energy), (50, 30));
    assert!(
        b.use_priority(),
        "different attack stats use charged move priority"
    );
}

// The count of fast moves is energy[0] turns of the ranked Pokemon's fast move, at least
// one, for both sides; each side gets that count times its own fast move's energy gain, at most 100.
#[test]
fn scenario_energy_uses_the_ranked_pokemons_turns() {
    let (p, o) = (
        poke("registeel", "LOCK_ON", &[]),
        poke("swampert", "MUD_SHOT", &[]),
    );
    let (pf, of) = (p.mv(p.fast_move.unwrap()), o.mv(o.fast_move.unwrap()));
    assert_ne!(
        pf.cooldown(),
        of.cooldown(),
        "the test needs fast moves of different cooldowns"
    );
    let want = |e: [i32; 2]| {
        let count = (e[0] * 500 / pf.cooldown()).max(1);
        let side = |gain: i32, e: i32| if e == 0 { 0 } else { (gain * count).min(100) };
        (side(pf.energy_gain(), e[0]), side(of.energy_gain(), e[1]))
    };
    for e in [[0, 0], [0, 4], [4, 0], [4, 6], [6, 4], [1, 1], [100, 100]] {
        assert_eq!(scenario_energy(&p, &o, e), want(e), "energy {e:?}");
    }
    let own = (of.energy_gain() * (4 * 500 / of.cooldown()).max(1)).min(100);
    assert_ne!(scenario_energy(&p, &o, [4, 4]).1, own);
}

/// Each charged move changes the form of Morpeko and the type of Aura Wheel, and a switch (reset_on_switch)
/// returns it to Full Belly.
#[test]
fn morpeko_changes_form_on_a_charged_move() {
    let mut pk = vec![
        poke(
            "morpeko_full_belly",
            "THUNDER_SHOCK",
            &["AURA_WHEEL_ELECTRIC", "none"],
        ),
        poke("medicham", "", &[]),
    ];
    let mut b = set(&mut pk, [0, 0]);
    assert_eq!(pk[0].active_form_id, "morpeko_full_belly");
    assert_eq!(charged_id(&pk[0], 0), "AURA_WHEEL_ELECTRIC");
    for (form, wheel) in [
        ("morpeko_hangry", "AURA_WHEEL_DARK"),
        ("morpeko_full_belly", "AURA_WHEEL_ELECTRIC"),
        ("morpeko_hangry", "AURA_WHEEL_DARK"),
    ] {
        throw_charged(&mut b, &mut pk, 0, 1);
        assert_eq!(pk[0].active_form_id, form);
        assert_eq!(charged_id(&pk[0], 0), wheel);
    }
    let arena = b.arena(&pk, 0);
    pk[0].reset(true, &arena).unwrap();
    assert_eq!(pk[0].active_form_id, "morpeko_full_belly");
    assert_eq!(charged_id(&pk[0], 0), "AURA_WHEEL_ELECTRIC");
}

// Mimikyu's disguise is a shield that uses no shield: the first charged move against it deals 1 damage, then it
// is busted and the next charged move deals its damage.
#[test]
fn mimikyu_disguise_blocks_one_charged_move() {
    let mut pk = vec![poke("medicham", "", &[]), poke("mimikyu", "", &[])];
    let mut b = set(&mut pk, [0, 0]);
    b.start_simulated(&mut pk).unwrap();
    let hp = pk[1].hp;
    throw_charged(&mut b, &mut pk, 0, 1);
    assert_eq!((pk[1].hp, pk[1].shields), (hp - 1, 0));
    assert_eq!(pk[1].active_form_id, "mimikyu_busted");
    throw_charged(&mut b, &mut pk, 0, 1);
    assert!(pk[1].hp < hp - 2, "a busted Mimikyu takes the damage");
}

// Aegislash: a charged move changes Shield Form to Blade Form (activate_charged); a shield returns it to Shield
// Form (activate_shield). In Shield Form a fast move gains 6 energy and deals 1 damage.
#[test]
fn aegislash_changes_form_on_charged_moves_and_shields() {
    let mut pk = vec![poke("aegislash_shield", "", &[]), poke("medicham", "", &[])];
    let mut b = set(&mut pk, [1, 1]);
    b.start_simulated(&mut pk).unwrap();
    assert_eq!(pk[0].active_form_id, AEGISLASH_SHIELD);
    let (hp, energy) = (pk[1].hp, pk[0].energy);
    let fast = pk[0].fast_move.unwrap();
    use_move(&mut b, &mut pk, 0, 1, fast, &mut NoObserver).unwrap();
    assert_eq!(
        (pk[1].hp, pk[0].energy),
        (hp - 1, energy + AEGISLASH_SHIELD_GAIN)
    );

    throw_charged(&mut b, &mut pk, 0, 1);
    assert_eq!(pk[0].active_form_id, "aegislash_blade");
    let m = pk[1].charged_moves.get(0).unwrap();
    pk[1].energy = pk[1].mv(m).energy();
    pk[1].bait_shields = 2; // the attacker always baits: the defender shields
    use_move(&mut b, &mut pk, 1, 0, m, &mut NoObserver).unwrap();
    assert_eq!(pk[0].shields, 0);
    assert_eq!(pk[0].active_form_id, AEGISLASH_SHIELD);
}

// Cramorant's Surf or Dive above half HP makes it gulping; an unshielded charged move against it then fires the
// Gulp Missile, an action inserted in the same turn.
#[test]
fn cramorant_fires_the_gulp_missile() {
    let mut pk = vec![
        poke("cramorant", "", &["SURF", "none"]),
        poke("medicham", "", &[]),
    ];
    let mut b = set(&mut pk, [0, 0]);
    b.start_simulated(&mut pk).unwrap();
    throw_charged(&mut b, &mut pk, 0, 1);
    assert_eq!(pk[0].active_form_id, CRAMORANT_GULPING);
    b.turn_actions.clear();
    b.action_index = 0;
    throw_charged(&mut b, &mut pk, 1, 0);
    let a = b.actions[b.turn_actions[0]];
    assert_eq!(
        a.kind,
        ActionKind::Charged(ChargedMove::Gulp(Gulp::Arrokuda))
    );
    assert_eq!(a.actor, pk[0].index);
}

// A battle ends when a Pokemon faints or the time passes the cap; the faint records the turn and the source.
#[test]
fn a_battle_ends_with_a_faint_or_the_time_cap() {
    let mut pk = vec![poke("registeel", "", &[]), poke("medicham", "", &[])];
    let mut b = set(&mut pk, [1, 1]);
    b.simulate(&mut pk).unwrap();
    let ttw = b.turns_to_win();
    assert!(pk[0].hp == 0 || pk[1].hp == 0 || b.duration() > TIME_CAP);
    for (s, p) in pk.iter().enumerate() {
        assert_eq!(p.hp == 0, ttw[s] == b.turns(), "slot {s}");
        assert_eq!(p.hp == 0, p.faint_source.is_some());
    }
    let r = b.battle_ratings();
    let w = b.winner();
    assert_eq!(
        w.slot,
        if r[0] > r[1] {
            Some(0)
        } else if r[1] > r[0] {
            Some(1)
        } else {
            None
        }
    );
}

// A shielded charged move deals 1 damage and uses one shield of the defender.
#[test]
fn a_shield_takes_the_damage_of_a_charged_move() {
    let mut pk = vec![poke("azumarill", "", &[]), poke("registeel", "", &[])];
    let mut b = set(&mut pk, [2, 2]);
    let mut rec = Record::default();
    b.simulate_observed(&mut pk, &mut rec).unwrap();
    let mut seen = false;
    for k in 1..rec.shields.len() {
        let (before, after) = (rec.shields[k - 1], rec.shields[k]);
        for s in 0..2 {
            if after[s] == before[s] - 1 {
                seen = true;
            }
            assert!(after[s] >= before[s] - 1, "one shield a turn");
        }
    }
    assert!(seen, "a shield was used");
}

// A mirror cell: both slots hold one Pokemon, so both sides share HP and energy; the battle ratings are equal and
// there is no winner. The Pokemon's index is that of its last slot.
#[test]
fn a_mirror_cell_is_a_tie() {
    let mut pk = vec![poke("swampert", "", &[])];
    let mut b = Battle::new();
    b.set_new_pokemon(&mut pk, 0, 0).unwrap();
    b.set_new_pokemon(&mut pk, 0, 1).unwrap();
    pk[0].set_shields(1);
    let mut rec = Record::default();
    b.simulate_observed(&mut pk, &mut rec).unwrap();
    let r = b.battle_ratings();
    assert_eq!(r[0], r[1]);
    assert_eq!(b.winner().slot, None);
    assert_eq!(pk[0].index, 1);
    assert!(rec.hp.iter().all(|h| h[0] == h[1]));
    assert!(
        rec.actions.iter().all(|a| a.actor == 1),
        "only the Pokemon of index 1 acts"
    );
}

// A battle on a reused Battle starts from the start values: the same cell twice gives the same result.
#[test]
fn a_reused_battle_replays_a_cell() {
    let mut pk = vec![
        poke("altaria", "", &[]),
        poke("medicham", "", &[]),
        poke("skarmory", "", &[]),
    ];
    let mut b = Battle::new();
    let play = |b: &mut Battle, pk: &mut [Pokemon], i: usize, j: usize| {
        b.set_new_pokemon(pk, i, 0).unwrap();
        b.set_new_pokemon(pk, j, 1).unwrap();
        pk[i].set_shields(1);
        pk[j].set_shields(1);
        b.simulate(pk).unwrap();
        (
            b.battle_ratings(),
            b.duration(),
            b.turns(),
            pk[i].hp,
            pk[j].hp,
        )
    };
    let first = play(&mut b, &mut pk, 0, 1);
    assert_eq!(play(&mut b, &mut pk, 0, 1), first);
    play(&mut b, &mut pk, 2, 1);
    assert_eq!(play(&mut b, &mut pk, 0, 1), first);
}

/// The battle initializes its Pokemon with its CP, so a
/// Super Mega stays at the level cap 50 at CP 10000 and gets 52 below it.
#[test]
fn mega_level_4_level_cap_by_cp() {
    for (cp, level_cap) in [(10000, 50.0), (2500, 52.0)] {
        let mut pk = vec![
            poke_of(gm(), "dragonite_mega", "", &[]),
            poke_of(gm(), "medicham", "", &[]),
        ];
        assert_eq!(pk[0].mega_level, 4, "supermega tag");
        let mut b = set(&mut pk, [0, 0]);
        b.set_cp(&mut pk, cp).unwrap();
        assert_eq!(pk[0].level_cap, level_cap, "CP {cp}");
        assert!(pk[0].level <= level_cap, "CP {cp}: level {}", pk[0].level);
    }
}

// The self-buffing rule of PvPoke's decideAction (fork
// hyrmedia-hector/pvpoke a977965d). Abomasnow's Icy Wind (45 energy, -1 Attack to the opponent) is ready and close
// to its best move Weather Ball (Ice) (35 energy) in DPE, and one Weather Ball does not KO Swampert: Icy Wind first.
#[test]
fn decide_action_prefers_a_self_buffing_move() {
    let mut pk = vec![
        poke_of(
            gm(),
            "abomasnow",
            "POWDER_SNOW",
            &["WEATHER_BALL_ICE", "ICY_WIND"],
        ),
        poke_of(
            gm(),
            "swampert",
            "MUD_SHOT",
            &["HYDRO_CANNON", "EARTHQUAKE"],
        ),
    ];
    let mut b = set(&mut pk, [0, 0]);
    b.start_simulated(&mut pk).unwrap();
    pk[0].optimize_move_timing = false;
    pk[0].energy = 45;

    let best = pk[0].best_charged_move.expect("best move");
    let buff = pk[0]
        .active_charged_moves
        .iter()
        .find(|&m| pk[0].mv(m).id() == "ICY_WIND")
        .expect("Icy Wind is active");
    let (bm, im) = (pk[0].mv(best), pk[0].mv(buff));
    assert_eq!(bm.id(), "WEATHER_BALL_ICE");
    assert!(!bm.self_buffing && im.self_buffing);
    assert!(im.dpe / bm.dpe > 0.6, "DPE ratio {}", im.dpe / bm.dpe);

    let got = logic::decide_action(&mut b, &mut pk, 0, 1).map(|m| pk[0].mv(m).id());
    assert_eq!(got, Some("ICY_WIND"));
}

/// A caller can change a stat between two battles of the same pair: the next battle uses the new damage.
#[test]
fn a_battle_uses_the_stats_that_the_caller_wrote() {
    let mut pk = [
        poke("azumarill", "BUBBLE", &["ICE_BEAM"]),
        poke("medicham", "COUNTER", &["ICE_PUNCH"]),
    ];
    let mut b = set(&mut pk, [0, 0]);
    let fast = pk[0].fast_move.expect("fast move");
    let mut lowered_damage = |pk: &mut [Pokemon]| {
        b.simulate(pk).expect("simulate");
        pk[0].stat_buffs = [0, 0];
        pk[1].stat_buffs = [0, -1];
        b.damage(pk, 0, 1, fast)
    };
    let before = lowered_damage(&mut pk);
    pk[1].stats.def /= 10.0;
    assert!(lowered_damage(&mut pk) > 5 * before);
}
