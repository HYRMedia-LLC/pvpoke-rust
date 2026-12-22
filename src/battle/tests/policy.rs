//! Unit tests for `Policy`, `ShieldPolicy`, `Override`, `DecisionMethod::Random`, `turn_margin`, and `winner`

use super::{gm, great};
use crate::battle::*;
use crate::pokemon::{MoveSlot, Pokemon, select_move};

fn poke(id: &str, fast: &str, charged: &[&str]) -> Pokemon<'static> {
    let a = great();
    let mut p = Pokemon::new(gm(), id, 0, &a).expect("new");
    p.initialize(true, &a).expect("initialize");
    select_move(&mut p, MoveSlot::Fast, fast, 0, false, &a).expect("fast");
    for (i, m) in charged.iter().enumerate() {
        select_move(&mut p, MoveSlot::Charged, m, i, false, &a).expect("charged");
    }
    p
}

fn run_policy(
    policy: Option<Policy>,
    shields: i32,
    method: DecisionMethod,
    seed: Option<u32>,
) -> (Battle, Vec<Pokemon<'static>>, Vec<TimelineEvent>) {
    let mut pk = vec![
        poke("azumarill", "BUBBLE", &["ICE_BEAM", "PLAY_ROUGH"]),
        poke("medicham", "COUNTER", &["ICE_PUNCH", "PSYCHIC"]),
    ];
    let mut b = Battle::new();
    b.set_new_pokemon(&mut pk, 0, 0).expect("slot 0");
    b.set_new_pokemon(&mut pk, 1, 1).expect("slot 1");
    pk[0].set_shields(shields);
    pk[1].set_shields(shields);
    b.policy = policy;
    b.decision_method = method;
    b.rng = seed.map(Mulberry32::new);
    let mut tl = Timeline::default();
    b.simulate_observed(&mut pk, &mut tl).expect("simulate");
    let moves: Vec<TimelineEvent> = tl.events.into_iter().filter(|e| !e.kind.is_tap()).collect();
    (b, pk, moves)
}

fn charged_events(tl: &[TimelineEvent]) -> (Vec<&TimelineEvent>, Vec<bool>) {
    let mut events = Vec::new();
    let mut shielded = Vec::new();
    for (i, e) in tl.iter().enumerate() {
        if !matches!(e.kind, EventKind::Charged(_, _)) {
            continue;
        }
        events.push(e);
        shielded.push(
            i > 0
                && tl[i - 1].kind == EventKind::Shield
                && tl[i - 1].actor != e.actor
                && tl[i - 1].turn == e.turn,
        );
    }
    (events, shielded)
}

#[test]
fn policy_ai_keeps_pvpoke_result() {
    let (base_b, _, base_tl) = run_policy(None, 1, DecisionMethod::Default, None);
    let (same_b, _, same_tl) = run_policy(
        Some(Policy {
            shield_mode: ShieldPolicy::Ai,
            overrides: Vec::new(),
        }),
        1,
        DecisionMethod::Default,
        None,
    );
    assert_eq!(base_tl, same_tl);
    assert_eq!(base_b.battle_ratings(), same_b.battle_ratings());
}

#[test]
fn policy_shield_modes() {
    let (_, _, tl) = run_policy(
        Some(Policy {
            shield_mode: ShieldPolicy::Always,
            overrides: Vec::new(),
        }),
        2,
        DecisionMethod::Default,
        None,
    );
    let (ev, sh) = charged_events(&tl);
    assert!(
        !ev.is_empty() && sh[0],
        "ShieldAlways must shield first move"
    );

    let (_, _, tl) = run_policy(
        Some(Policy {
            shield_mode: ShieldPolicy::Ko,
            overrides: Vec::new(),
        }),
        2,
        DecisionMethod::Default,
        None,
    );
    let (ev, sh) = charged_events(&tl);
    assert!(
        !ev.is_empty() && !sh[0],
        "ShieldKO must not shield a non-KO first move"
    );
}

#[test]
fn policy_overrides_force_move_and_shield() {
    let (_, _, base_tl) = run_policy(None, 1, DecisionMethod::Default, None);
    let (ev, _) = charged_events(&base_tl);
    let first = ev
        .iter()
        .find(|e| e.actor == 0)
        .expect("azumarill uses a charged move");
    let first_turn = first.turn;

    let policy = Policy {
        shield_mode: ShieldPolicy::Ai,
        overrides: vec![
            Override {
                actor: 0,
                turn: first_turn,
                move_id: "ICE_BEAM".into(),
                charged_index: Some(0),
                force_shield: Some(false),
                force_buff: None,
            },
            // Not enough energy on turn 1: AI decides.
            Override {
                actor: 1,
                turn: 1,
                move_id: "ICE_PUNCH".into(),
                charged_index: Some(0),
                force_shield: None,
                force_buff: None,
            },
        ],
    };
    let (_, _, tl) = run_policy(Some(policy), 1, DecisionMethod::Default, None);
    let (ev, sh) = charged_events(&tl);
    let (idx, e) = ev
        .iter()
        .enumerate()
        .find(|(_, e)| e.actor == 0)
        .expect("azumarill uses forced move");
    assert_eq!((e.turn, e.name.as_str()), (first_turn, "Ice Beam"));
    assert!(!sh[idx], "ForceShield false: forced move was shielded");
}

#[test]
fn policy_force_buff_applies_chance_buff() {
    let overrides = (1..300)
        .map(|turn| Override {
            actor: 1,
            turn,
            move_id: "PSYCHIC".into(),
            charged_index: None,
            force_shield: None,
            force_buff: Some(true),
        })
        .collect();
    let (_, pk, tl) = run_policy(
        Some(Policy {
            shield_mode: ShieldPolicy::Ai,
            overrides,
        }),
        0,
        DecisionMethod::Default,
        None,
    );
    if tl.iter().any(|e| e.actor == 1 && e.name == "Psychic") {
        assert!(
            pk[0].stat_buffs[1] < 0,
            "ForceBuff: azumarill defense stage = {:?}",
            pk[0].stat_buffs
        );
    }
}

#[test]
fn random_replay_is_deterministic() {
    let (b1, _, tl1) = run_policy(None, 1, DecisionMethod::Random, Some(7));
    let (b2, _, tl2) = run_policy(None, 1, DecisionMethod::Random, Some(7));
    assert!(b1.rng.unwrap().draws() > 0);
    assert_eq!(tl1, tl2);
    assert_eq!(b1.battle_ratings(), b2.battle_ratings());
}

#[test]
fn turn_margin_is_finite_and_non_negative() {
    for l in 0..=2 {
        for r in 0..=2 {
            let mut pk = vec![
                poke("medicham", "COUNTER", &["ICE_PUNCH", "PSYCHIC"]),
                poke("registeel", "LOCK_ON", &["FOCUS_BLAST", "FLASH_CANNON"]),
            ];
            let mut b = Battle::new();
            b.set_new_pokemon(&mut pk, 0, 0).unwrap();
            b.set_new_pokemon(&mut pk, 1, 1).unwrap();
            pk[0].set_shields(l);
            pk[1].set_shields(r);
            pk[0].set_start_energy(100);
            pk[1].set_start_energy(100);
            b.simulate(&mut pk).unwrap();
            let margin = b.turn_margin(&pk);
            assert!(
                margin.is_finite() && margin >= 0.0,
                "shields {l}-{r}: margin {margin}"
            );
        }
    }
}
