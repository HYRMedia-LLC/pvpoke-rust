//! The random action choice of PvPoke's ActionLogic.js, and the policy that replaces selected decisions of a
//! simulated battle.

use super::random::{Weighted, choose_option};
use super::{Battle, ENERGY_CAP};
use crate::pokemon::{MoveId, Pokemon};

/// How the Pokemon of a simulated battle decide: the default battle logic and shield rules, or random choices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DecisionMethod {
    #[default]
    Default,
    Random,
}

/// How a defender with shields decides to shield a charged move in a simulated battle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShieldPolicy {
    /// Keep the decision of the battle logic.
    #[default]
    Ai,
    /// Shield every charged move.
    Always,
    /// Shield only a charged move whose damage is at least the defender's HP.
    Ko,
}

/// The player's choice for one turn of one actor. `move_id` names the charged move the choice applies to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Override {
    pub actor: usize,
    pub turn: i32,
    pub move_id: String,
    /// `Some(i)` forces `charged_moves[i]` on this turn when the Pokemon has the energy. `None` keeps the AI decision.
    pub charged_index: Option<usize>,
    /// When set, decides the opponent's shield for this charged move.
    pub force_shield: Option<bool>,
    /// When set, decides whether the chance buff of this charged move applies.
    pub force_buff: Option<bool>,
}

/// Overrides and shield mode for a simulated battle (`Battle::policy`). `None` keeps every AI decision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    /// Replaces the AI's shield decision when the defender can shield. Ignored in `DecisionMethod::Random`.
    pub shield_mode: ShieldPolicy,
    /// Per-turn actor overrides. At most one entry names an actor and a turn.
    pub overrides: Vec<Override>,
}

/// The override of `actor` on the current turn for a charged move, if any.
fn find_override<'b>(b: &'b Battle, actor: usize, move_id: &str) -> Option<&'b Override> {
    let overrides = &b.policy.as_ref()?.overrides;
    overrides
        .iter()
        .find(|o| o.actor == actor && o.turn == b.turns && o.move_id == move_id)
}

/// The charged slot that the policy forces p to use on the current turn: none without an override, or when p lacks
/// the energy.
pub(super) fn override_action(b: &Battle, p: &Pokemon) -> Option<usize> {
    let overrides = &b.policy.as_ref()?.overrides;
    let slot = overrides
        .iter()
        .filter(|o| o.actor == p.index && o.turn == b.turns)
        .find_map(|o| o.charged_index)?;
    let m = p.charged_moves.get(slot)?;
    (p.energy >= p.mv(m).energy()).then_some(slot)
}

/// Whether the defender shields charged move m, from the decision of the battle logic and the policy.
pub(super) fn shield_policy(
    b: &Battle,
    use_shield: bool,
    attacker: &Pokemon,
    defender: &Pokemon,
    m: MoveId,
    damage: i32,
) -> bool {
    let Some(policy) = b.policy.as_ref() else {
        return use_shield;
    };
    let forced = find_override(b, attacker.index, attacker.mv(m).id());
    if let Some(force) = forced.and_then(|o| o.force_shield) {
        return force;
    }
    if b.decision_method == DecisionMethod::Random {
        return use_shield;
    }
    match policy.shield_mode {
        ShieldPolicy::Ai => use_shield,
        ShieldPolicy::Always => true,
        ShieldPolicy::Ko => damage >= defender.hp,
    }
}

/// Whether the stat changes of move m apply, from the roll and the policy.
pub(super) fn buff_policy(b: &Battle, apply: bool, attacker: &Pokemon, m: MoveId) -> bool {
    find_override(b, attacker.index, attacker.mv(m).id())
        .and_then(|o| o.force_buff)
        .unwrap_or(apply)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RandomChoice {
    Charged(usize),
    Fast,
}

/// `decideRandomAction`: chooses an action at random, weighted by energy and damage (`DecisionMethod::Random`).
pub(super) fn decide_random_action(
    b: &mut Battle,
    pk: &mut [Pokemon],
    p: usize,
    o: usize,
) -> Option<MoveId> {
    let mut fast_move_weight = 10.0;
    let mut has_knockout_move = false;
    let ac = pk[p].active_charged_moves;

    #[derive(Clone, Copy)]
    struct ChargedValue {
        move_id: MoveId,
        damage: i32,
        weight: f64,
        index: usize,
    }

    let mut values = [ChargedValue {
        move_id: MoveId(0),
        damage: 0,
        weight: 0.0,
        index: 0,
    }; 3];
    let mut val_len = 0usize;

    for i in 0..ac.len() {
        let m = ac.get(i);
        if pk[p].energy >= pk[p].mv(m).energy() {
            let damage = b.damage(pk, p, o, m);
            pk[p].mv_mut(m).damage = damage;
            let energy = pk[p].energy;
            let best_energy = pk[p].best_charged_move.map_or(0, |b| pk[p].mv(b).energy());
            let mut weight = if energy < best_energy {
                (f64::from(energy) / 50.0).round()
            } else {
                (f64::from(energy) / 4.0).round()
            };
            if has_knockout_move {
                weight = 0.0;
            }
            if damage >= pk[o].hp && pk[o].shields == 0 {
                fast_move_weight = 0.0;
                has_knockout_move = true;
            }
            if i > 0 {
                let m0 = pk[p].mv(ac.get(0));
                let mi = pk[p].mv(m);
                if mi.damage < m0.damage && mi.energy() >= m0.energy() && !mi.self_buffing {
                    weight = 0.0;
                }
            }
            if energy == ENERGY_CAP {
                weight *= 2.0;
            }
            values[val_len] = ChargedValue {
                move_id: m,
                damage,
                weight,
                index: i,
            };
            val_len += 1;
        }
    }

    if val_len > 1 {
        let opp_hp = pk[o].hp;
        let opp_shields = pk[o].shields;
        if values[0].damage >= opp_hp && values[1].damage >= opp_hp && opp_shields > 0 {
            let m0 = pk[p].mv(values[0].move_id);
            let m1 = pk[p].mv(values[1].move_id);
            if m0.self_debuffing && !m1.self_debuffing && m1.energy() <= m0.energy() {
                values[0].weight = 0.0;
            } else if m1.self_debuffing && !m0.self_debuffing && m0.energy() <= m1.energy() {
                values[1].weight = 0.0;
            }
        }
    }

    let mut options = [Weighted {
        name: RandomChoice::Fast,
        weight: 0.0,
    }; 4];
    for (k, v) in values[..val_len].iter().enumerate() {
        options[k] = Weighted {
            name: RandomChoice::Charged(v.index),
            weight: v.weight,
        };
    }
    options[val_len] = Weighted {
        name: RandomChoice::Fast,
        weight: fast_move_weight,
    };
    let r = b.random();
    let chosen = choose_option(r, &options[..=val_len]);
    match chosen.name {
        RandomChoice::Charged(0) => Some(ac.get(0)),
        RandomChoice::Charged(1) => Some(ac.get(1)),
        // FAST_MOVE and CHARGED_MOVE_2 use the fast move.
        _ => None,
    }
}
