//! Shield decisions, shield effects and Mimikyu's disguise.

use super::policy::shield_policy;
use super::random::{Weighted, choose_option};
use super::timeline::{NewEvent, push_event, shield_display_time};
use super::wouldshield::{ShieldDecision, would_shield};
use super::{
    Battle, CHARGED_MINIGAME_TIME, DecisionMethod, Error, EventKind, Observer,
    SHIELD_DISPLAY_OFFSET, Value, alternative_form, fast_of,
};
use crate::gamemaster::Trigger;
use crate::pokemon::{BuffTarget, MoveId, Pokemon};

// Shield rule constants.
const AEGIS_SHIELD_DAMAGE_FACTOR: f64 = 2.0;
const CRAMORANT_SHIELD_DAMAGE_FACTOR: f64 = 2.2;
const CRAMORANT_DIVE_RATIO: f64 = 0.33;
const RANDOM_SHIELD_KO75: f64 = 0.75;
const RANDOM_SHIELD_KO95: f64 = 0.95;
const RANDOM_SHIELD_BONUS: f64 = 10.0;

/// Whether list Pokemon d, which has a shield, shields move m of a. In a real-time battle that is `force_shields`, the
/// decision of the AI, while the player of d has a shield. In a simulated battle it is `decide_shield` with the policy.
pub(super) fn shields_move(
    b: &mut Battle,
    pk: &mut [Pokemon],
    (a, d, m): (usize, usize, MoveId),
    damage: i32,
    force_shields: bool,
) -> Result<bool, Error> {
    if b.real_time {
        if !force_shields {
            return Ok(false);
        }
        would_shield(b, pk, a, d, m); // It writes the damage of the move.
        return Ok(b.players[pk[d].index].shields != 0);
    }
    let use_shield = decide_shield(b, pk, a, d, m, damage)?;
    Ok(shield_policy(b, use_shield, &pk[a], &pk[d], m, damage))
}

/// `decideShield`: whether list Pokemon d shields move m of a (it can shield). The answer defaults to yes;
/// `would_shield` always runs (it writes the move's damage), and each later rule that matches sets the
/// answer, so a later rule overrides an earlier one.
fn decide_shield(
    b: &mut Battle,
    pk: &mut [Pokemon],
    a: usize,
    d: usize,
    m: MoveId,
    damage: i32,
) -> Result<bool, Error> {
    let mut use_shield = true;
    let shield_decision = would_shield(b, pk, a, d, m);
    let would = shield_decision.value;

    // Don't shield early PUP's, Acid Sprays, or similar moves.
    let mv = pk[a].mv(m);
    if mv.has_buffs() && mv.self_buffing {
        let t = mv.buff_target;
        if t == Some(BuffTarget::User) && mv.buffs[0] > 0
            || t == Some(BuffTarget::Opponent) && mv.buffs[1] < 0
        {
            use_shield = would;
        }
        // For moves with multiple targets.
        if t == Some(BuffTarget::Both) && (mv.buffs_self[0] > 0 || mv.buffs_opponent[1] < 0) {
            use_shield = would;
        }
    }

    // Don't shield early moves if the defender has a defense debuffing move.
    if let Some(best) = pk[d].best_charged_move
        && pk[d].mv(best).self_defense_debuffing
    {
        if pk[a].shields > 0 {
            use_shield = would;
        } else if pk[a].best_charged_move.is_some() {
            // If the attacker has no shields, shield this attack if the defender's next move will knock
            // out the attacker. The counts are floats: an energy surplus gives a negative count.
            let (dp, ap) = (&pk[d], &pk[a]);
            let (dfm, bm) = (dp.mv(fast_of(dp)), dp.mv(best));
            let fast_to_next =
                (f64::from(bm.energy() - dp.energy) / f64::from(dfm.energy_gain())).ceil();
            let turns_to_next = fast_to_next * f64::from(dfm.turns());
            let cycle_damage = fast_to_next * f64::from(dfm.damage) + f64::from(bm.damage);

            if ap.active_charged_moves.is_empty() {
                return Err(Error::NoMove);
            }
            let afm = ap.mv(fast_of(ap));
            let first = ap.mv(ap.active_charged_moves.get(0));
            let mut attacker_turns =
                (f64::from(first.energy() - ap.energy) / f64::from(afm.energy_gain())).ceil()
                    * f64::from(afm.turns());
            if ap.stats.atk > dp.stats.atk {
                attacker_turns -= 1.0;
            }
            if turns_to_next >= attacker_turns && f64::from(ap.hp) <= cycle_damage {
                use_shield = would;
            }
        }
    }

    let (dp, damage) = (&pk[d], f64::from(damage));
    // Save shields in Aegislash Shield Form to protect Blade Form.
    if dp.special.is_aegislash_shield() && damage * AEGIS_SHIELD_DAMAGE_FACTOR < f64::from(dp.hp) {
        use_shield = would;
    }
    // Save shields in Cramorant's gulping or gorging form to fire the Gulp Missile earlier.
    if dp.special.is_cramorant_gulp() && damage * CRAMORANT_SHIELD_DAMAGE_FACTOR < f64::from(dp.hp)
    {
        use_shield = would;
    }
    // Don't shield early Cramorant Dives or Surfs to save for later attacks.
    if pk[a].special.is_cramorant() && dp.hp > 0 && damage / f64::from(dp.hp) < CRAMORANT_DIVE_RATIO
    {
        use_shield = would;
    }
    if b.decision_method == DecisionMethod::Random {
        use_shield = decide_random_shield(b, pk, (a, d, m), damage, &shield_decision)?;
    }
    Ok(use_shield)
}

/// The random choice of `decide_shield` for attack (a, d, m), with the weights of the decision.
fn decide_random_shield(
    b: &mut Battle,
    pk: &[Pokemon],
    (a, d, m): (usize, usize, MoveId),
    damage: f64,
    decision: &ShieldDecision,
) -> Result<bool, Error> {
    let mut shield_weight = decision.shield_weight;
    let mut no_shield_weight = decision.no_shield_weight;
    let cm = pk[a].charged_moves;
    let c0 = cm.get(0).ok_or(Error::NoMove)?;
    if cm.len() > 1 && cm.get(1).is_none() {
        return Err(Error::NoMove);
    }
    let mut lowest_energy = pk[a].mv(c0).energy();
    let mut lowest_damage = pk[a].mv(c0).damage;
    if let Some(c1) = cm.get(1) {
        let m1 = pk[a].mv(c1);
        if m1.energy() < lowest_energy {
            lowest_energy = m1.energy();
        }
        if m1.damage < lowest_damage {
            lowest_damage = m1.damage;
        }
    }
    let hp = f64::from(pk[d].hp);
    let move_energy = pk[a].mv(m).energy();
    if move_energy == lowest_energy && damage >= hp * RANDOM_SHIELD_KO75 {
        shield_weight += RANDOM_SHIELD_BONUS;
    }
    if move_energy == lowest_energy && damage >= hp * RANDOM_SHIELD_KO95 {
        no_shield_weight = 0.0;
    }
    if f64::from(lowest_damage) >= hp * RANDOM_SHIELD_KO95 {
        no_shield_weight = 0.0;
    }
    let r = b.random();
    let options = [
        Weighted {
            name: true,
            weight: shield_weight,
        },
        Weighted {
            name: false,
            weight: no_shield_weight,
        },
    ];
    Ok(choose_option(r, &options).name)
}

/// `applyShield`: the shielded move deals 1 damage, the defender loses a shield, Aegislash in Blade Form
/// returns to Shield Form, and the time rule runs. The shield event uses the time before the time rule.
pub(super) fn apply_shield<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    d: usize,
    damage: i32,
    display_time: &mut i32,
    obs: &mut O,
) -> Result<i32, Error> {
    pk[d].shields -= 1;
    b.round_shield_used = true;
    if let Some(p) = b.players.get_mut(pk[d].index) {
        p.use_shield();
    }
    if b.real_time {
        pk[d].shields_used += 1;
    }
    let mut form_changed = false;
    if let Some(fc) = pk[d].form_change
        && fc.trigger == Trigger::ActivateShield
        && pk[d].active_form_id != alternative_form(fc)
    {
        let arena = b.arena(pk, d);
        pk[d].change_form(alternative_form(fc), &arena)?;
        form_changed = true;
    }
    if O::EVENTS {
        let mut values = vec![Value::Int(damage - 1)];
        if form_changed {
            values.push(Value::Text("Form Change".to_string()));
        }
        let (actor, time) = (pk[d].index, b.time + SHIELD_DISPLAY_OFFSET);
        push_event(
            b,
            pk,
            obs,
            NewEvent {
                kind: EventKind::Shield,
                name: "Shield",
                actor,
                time,
                values,
                editable: true,
            },
        );
    }
    shield_display_time(b, display_time);
    if b.round_charged_move_used == 0 {
        b.time += CHARGED_MINIGAME_TIME;
    }
    Ok(1)
}

/// `applyDisguise`: Mimikyu's disguise is a shield (1 damage, the round's shield flag, the time rule) that
/// uses no shield. The form change happens after the hit.
pub(super) fn apply_disguise<O: Observer>(
    b: &mut Battle,
    pk: &[Pokemon],
    d: usize,
    damage: i32,
    display_time: &mut i32,
    obs: &mut O,
) -> i32 {
    b.round_shield_used = true;
    if O::EVENTS {
        let values = vec![
            Value::Int(damage - 1),
            Value::Text("Form Change".to_string()),
            Value::Text("-1 Defense".to_string()),
        ];
        let (actor, time) = (pk[d].index, b.time + SHIELD_DISPLAY_OFFSET);
        let kind = EventKind::ShieldSpecial;
        push_event(
            b,
            pk,
            obs,
            NewEvent {
                kind,
                name: "Disguise Busted",
                actor,
                time,
                values,
                editable: true,
            },
        );
    }
    shield_display_time(b, display_time);
    if b.round_charged_move_used == 0 {
        b.time += CHARGED_MINIGAME_TIME;
    }
    1
}
