//! Move damage, shields, stat changes and form changes.

use super::policy::buff_policy;
use super::shield::{apply_disguise, apply_shield, shields_move};
use super::step::new_action;
use super::timeline::{BuffKind, NewEvent, move_values, push_event};
use super::{
    AEGISLASH_SHIELD_GAIN, ActionKind, Battle, CHARGED_MINIGAME_TIME, CRAMORANT, CRAMORANT_GORGING,
    CRAMORANT_GULPING, ChargedMove, ENERGY_CAP, Error, EventKind, GULP_GULPING_HP_RATIO, Gulp,
    INSTANT_DISPLAY_TIME, INSTANT_MOVE_TIME, Observer, SHIELD_DISPLAY_OFFSET, TURN_MS, Value,
    alternative_form, fast_of,
};
use crate::gamemaster::{FormChange, FormChangeEffect, Trigger};
use crate::pokemon::{BuffTarget, FaintSource, MoveId, MoveTags, Pokemon};

/// The buff chance modifier of a simulated battle: chance buffs are deterministic. A real-time battle has none.
const BUFF_CHANCE_SIMULATED: f64 = -1.0;

/// Whether the form change names the move: "ANY" or its id.
fn names_move(fc: &FormChange, id: &str) -> bool {
    matches!(fc.move_id.as_deref(), Some(m) if m == "ANY" || m == id)
}

/// Fast-move specialized path for simulated battles with no event observer: avoids charged-move, shield,
/// disguise, Cramorant Gulp Missile, and display-time branches.
#[inline]
pub(super) fn use_fast_move_silent<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    a: usize,
    d: usize,
    m: MoveId,
    obs: &mut O,
) -> Result<(), Error> {
    let mut damage = b.damage(pk, a, d, m);
    let p = &mut pk[a];
    p.mv_mut(m).damage = damage;
    let aegis_shield = p.special.is_aegislash_shield();
    let energy_gain = if aegis_shield {
        AEGISLASH_SHIELD_GAIN
    } else {
        p.mv(m).energy_gain()
    };
    p.energy = (p.energy + energy_gain).min(ENERGY_CAP);
    if aegis_shield && p.mv(m).energy_gain() > 0 {
        damage = 1;
    }
    pk[d].hp = (pk[d].hp - damage).max(0);
    if pk[a].mv(m).has_buffs() {
        let _ = apply_move_buffs(b, pk, a, d, m);
    }
    if pk[d].form_change.is_some() {
        hp_form_change(b, pk, d, false, obs)?;
    }
    if pk[d].hp <= 0 {
        pk[d].faint_source = Some(FaintSource::Fast);
    }
    Ok(())
}

/// `useMove` of list Pokemon a against list Pokemon d with move m (charge 1), in this order: the
/// pre-attack form change (Aegislash shield to blade on a charged move); the damage, written to the move
/// before any shield effect; for a charged move the energy cost, the time rule, the shield decision and the
/// shield, the Mimikyu disguise; for a fast move the energy gain (6 in Aegislash Shield Form), capped at 100;
/// Aegislash Shield Form fast damage is 1; the HP loss (not below 0); the stat changes (with the
/// deterministic chance meter); the attacker's post-attack form change, the Gulp Missile insertion, the
/// defender's charged_move_damage form change, the "hp" form change, and the faint source. With an observer
/// of events, the tap events, the shield events and the move event at its display time.
pub(super) fn use_move<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    a: usize,
    d: usize,
    m: MoveId,
    obs: &mut O,
) -> Result<(), Error> {
    use_move_shielded(b, pk, a, d, m, false, obs)
}

/// `use_move`. In a real-time battle the defender shields only when `force_shields` (the AI's decision) and its player
/// has a shield, a charged move against a fainted defender clears the action queues, the Gulp Missile turns the turn
/// counter back, and a faint clears the queue.
pub(super) fn use_move_shielded<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    a: usize,
    d: usize,
    m: MoveId,
    force_shields: bool,
    obs: &mut O,
) -> Result<(), Error> {
    let u = MoveInUse::new(pk, a, m);
    let changed_before = change_form_before_attack(b, pk, u)?;

    let mut damage = b.damage(pk, a, d, m);
    pk[a].mv_mut(m).damage = damage;
    let mut display_time = b.time;
    let mut used_shield = false;
    if u.charged {
        pk[a].energy -= pk[a].mv(m).energy();
        start_charged_move(b, pk, u, obs);
        if pk[d].shields > 0 && !u.instant && shields_move(b, pk, (a, d, m), damage, force_shields)?
        {
            damage = apply_shield(b, pk, d, damage, &mut display_time, obs)?;
            used_shield = true;
        }
        // Mimikyu's disguise works like a shield.
        if let Some(fc) = pk[d].form_change
            && fc.trigger == Trigger::ChargedMoveDamage
            && fc.effect == Some(FormChangeEffect::Protect)
            && !used_shield
            && !u.instant
        {
            damage = apply_disguise(b, pk, d, damage, &mut display_time, obs);
        }
        if b.real_time && pk[d].hp <= 0 {
            b.turn_actions.clear();
            b.queued.clear();
        }
    } else {
        let p = &mut pk[a];
        let mut energy_gain = p.mv(fast_of(p)).energy_gain();
        if p.special.is_aegislash_shield() {
            energy_gain = AEGISLASH_SHIELD_GAIN;
        }
        p.energy = (p.energy + energy_gain).min(ENERGY_CAP);
    }

    if pk[a].special.is_aegislash_shield() && pk[a].mv(m).energy_gain() > 0 {
        damage = 1;
    }
    pk[d].hp = (pk[d].hp - damage).max(0);
    display_time += display_offset(b, &pk[a], u);

    let buff = apply_move_buffs(b, pk, a, d, m);
    let mut values = if O::EVENTS {
        move_values(pk, a, d, m, damage, buff)
    } else {
        Vec::new()
    };
    let changed_after = change_form_after_attack(b, pk, u)?;
    if O::EVENTS && (changed_before || changed_after) {
        values.push(Value::Text("Form Change".to_string()));
    }

    if u.charged && !used_shield && !u.instant {
        insert_gulp_missile(b, &pk[d]);
        change_form_after_damage(b, pk, d)?;
    }
    hp_form_change(b, pk, d, u.charged, obs)?;

    if O::EVENTS {
        let mv = pk[a].mv(m);
        let t = mv.move_type();
        let kind = if u.charged {
            EventKind::Charged(t, buff)
        } else {
            EventKind::Fast(t, buff)
        };
        let (name, editable) = (mv.name(), !mv.tags.has(MoveTags::UNEDITABLE));
        let actor = pk[a].index;
        push_event(
            b,
            pk,
            obs,
            NewEvent {
                kind,
                name,
                actor,
                time: display_time,
                values,
                editable,
            },
        );
    }

    if pk[d].hp <= 0 {
        pk[d].faint_source = Some(if u.charged {
            FaintSource::Charged
        } else {
            FaintSource::Fast
        });
        if b.real_time {
            b.queued.clear();
        }
    }
    Ok(())
}

/// Move m of list Pokemon a, with the values of the move that no form change alters.
#[derive(Clone, Copy)]
struct MoveInUse<'gm> {
    a: usize,
    m: MoveId,
    charged: bool,
    instant: bool,
    id: &'gm str,
}

impl<'gm> MoveInUse<'gm> {
    fn new(pk: &[Pokemon<'gm>], a: usize, m: MoveId) -> MoveInUse<'gm> {
        let mv = pk[a].mv(m);
        MoveInUse {
            a,
            m,
            charged: mv.charged,
            instant: mv.tags.has(MoveTags::INSTANT),
            id: mv.id(),
        }
    }
}

/// The attacker's pre-attack form change; whether it changed.
fn change_form_before_attack(b: &Battle, pk: &mut [Pokemon], u: MoveInUse) -> Result<bool, Error> {
    if let Some(fc) = pk[u.a].form_change
        && fc.trigger == Trigger::ActivateCharged
        && pk[u.a].active_form_id != alternative_form(fc)
        && u.charged
        && names_move(fc, u.id)
    {
        let arena = b.arena(pk, u.a);
        pk[u.a].change_form(alternative_form(fc), &arena)?;
        return Ok(true);
    }
    Ok(false)
}

/// The time rule of a charged move, and its swipe events.
fn start_charged_move<O: Observer>(b: &mut Battle, pk: &[Pokemon], u: MoveInUse, obs: &mut O) {
    let charged_move_time = if u.instant {
        INSTANT_MOVE_TIME
    } else {
        CHARGED_MINIGAME_TIME
    };
    if b.use_priority && b.round_charged_move_used > 0 && !b.round_shield_used {
        b.time += charged_move_time;
    }
    if O::EVENTS {
        b.display_time += charged_move_time;
        if O::TAPS && !u.instant {
            let p = &pk[u.a];
            let kind = EventKind::Swipe(p.mv(u.m).move_type());
            for i in 0..8 {
                let (time, values) = (b.time + 1000 * i, vec![Value::Int(i)]);
                push_event(
                    b,
                    pk,
                    obs,
                    NewEvent {
                        kind,
                        name: "Swipe",
                        actor: p.index,
                        time,
                        values,
                        editable: true,
                    },
                );
            }
        }
    }
}

/// The time from the use of a move by p to its display, so events do not overlap.
fn display_offset(b: &Battle, p: &Pokemon, u: MoveInUse) -> i32 {
    let mut offset = 0;
    if u.charged {
        offset += SHIELD_DISPLAY_OFFSET;
        if b.use_priority && b.round_charged_move_used > 0 && !b.round_shield_used {
            offset += if u.instant {
                INSTANT_DISPLAY_TIME
            } else {
                CHARGED_MINIGAME_TIME
            };
        }
    } else if b.round_shield_used {
        offset -= CHARGED_MINIGAME_TIME;
    }
    if p.mv(u.m).energy_gain() > 0 && b.round_charged_move_used != 0 {
        offset += CHARGED_MINIGAME_TIME;
    }
    offset
}

/// The attacker's post-attack form change; whether it changed.
fn change_form_after_attack(b: &Battle, pk: &mut [Pokemon], u: MoveInUse) -> Result<bool, Error> {
    let p = &pk[u.a];
    if let Some(fc) = p.form_change
        && fc.trigger == Trigger::ChargedMove
        && u.charged
        && (names_move(fc, u.id) || fc.move_ids.iter().any(|x| x == u.id))
    {
        let mut new_form = alternative_form(fc);
        if new_form == "variable" && p.species_id == CRAMORANT {
            let hp = f64::from(p.hp) / f64::from(p.stats.hp);
            new_form = if hp > GULP_GULPING_HP_RATIO {
                CRAMORANT_GULPING
            } else {
                CRAMORANT_GORGING
            };
        }
        if p.active_form_id != new_form {
            let arena = b.arena(pk, u.a);
            pk[u.a].change_form(new_form, &arena)?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Cramorant's Gulp Missile after a charged move hit p: the next action of this turn (no priority bonus, no new
/// sort).
fn insert_gulp_missile(b: &mut Battle, p: &Pokemon) {
    if !p.special.is_cramorant_gulp() {
        return;
    }
    let gulp = if p.active_form_id == CRAMORANT_GORGING {
        Gulp::Pikachu
    } else {
        Gulp::Arrokuda
    };
    let kind = ActionKind::Charged(ChargedMove::Gulp(gulp));
    let ai = new_action(b, kind, p.index, p.priority);
    let at = b.action_index.min(b.turn_actions.len());
    b.turn_actions.insert(at, ai);
    // In a real-time battle the move resolves in a timer after the step. The turn goes back so that the next step
    // keeps the action.
    if b.real_time {
        b.turns -= 1;
    }
}

/// The form change of list Pokemon d after the damage of a charged move.
fn change_form_after_damage(b: &Battle, pk: &mut [Pokemon], d: usize) -> Result<(), Error> {
    if let Some(fc) = pk[d].form_change
        && fc.trigger == Trigger::ChargedMoveDamage
        && pk[d].active_form_id != alternative_form(fc)
    {
        let arena = b.arena(pk, d);
        pk[d].change_form(alternative_form(fc), &arena)?;
    }
    Ok(())
}

/// The stat changes of move m. Certain ones always apply. A chance below 1 applies each time the meter of the move
/// passes a whole number in a simulated battle, and by the roll in a real-time battle. It returns the kind of the stat
/// changes that applied.
fn apply_move_buffs(
    b: &mut Battle,
    pk: &mut [Pokemon],
    a: usize,
    d: usize,
    m: MoveId,
) -> Option<BuffKind> {
    if !pk[a].mv(m).has_buffs() {
        return None;
    }
    let mut buff_roll = b.random();
    let simulated = !b.real_time;
    if simulated {
        buff_roll += BUFF_CHANCE_SIMULATED;
    }
    let mv = pk[a].mv_mut(m);
    let certain = mv.certain_buffs();
    if certain && simulated {
        buff_roll += 1.0; // Force guaranteed buffs.
    }
    if let Some(chance) = mv.buff_apply_chance
        && chance < 1.0
        && mv.uses_buff_meter
        && simulated
    {
        let start_apply_count = mv.buff_apply_meter.floor();
        mv.buff_apply_meter += chance;
        if start_apply_count < mv.buff_apply_meter.floor() {
            buff_roll += 2.0;
        }
    }
    let apply = certain || mv.buff_apply_chance.is_some_and(|c| buff_roll > 1.0 - c);
    let (target, buffs, own, theirs) = (mv.buff_target, mv.buffs, mv.buffs_self, mv.buffs_opponent);
    if !buff_policy(b, apply, &pk[a], m) {
        return None;
    }
    match target {
        Some(BuffTarget::Opponent) => pk[d].apply_stat_buffs(buffs),
        Some(BuffTarget::Both) => pk[d].apply_stat_buffs(theirs),
        _ => {}
    }
    match target {
        Some(BuffTarget::User) => pk[a].apply_stat_buffs(buffs),
        Some(BuffTarget::Both) => pk[a].apply_stat_buffs(own),
        _ => {}
    }
    Some(if buffs[0] > 0 || buffs[1] > 0 {
        BuffKind::Buff
    } else {
        BuffKind::Debuff
    })
}

/// `hpFormChange`: list Pokemon d with HP above 0 and below the form change's share of its maximum HP
/// changes to the alternative form (Minior: Meteor Form to Core Form below 50%). The animation time goes on
/// the clock, and both Pokemon wait one turn at the end of the turn. The form change event shows the old and
/// the new form name.
fn hp_form_change<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    d: usize,
    charged: bool,
    obs: &mut O,
) -> Result<(), Error> {
    let Some(fc) = pk[d].form_change else {
        return Ok(());
    };
    let amount = fc.amount.unwrap_or(0.0);
    if fc.trigger != Trigger::Hp || amount == 0.0 {
        return Ok(());
    }
    let p = &pk[d];
    if !(f64::from(p.hp) / f64::from(p.stats.hp) < amount && p.hp > 0) {
        return Ok(());
    }
    let old_name = if O::EVENTS {
        p.species_name.to_string()
    } else {
        String::new()
    };
    let arena = b.arena(pk, d);
    pk[d].change_form(alternative_form(fc), &arena)?;
    if O::EVENTS {
        let after = if charged {
            CHARGED_MINIGAME_TIME
        } else {
            TURN_MS
        };
        let text = format!("{old_name} &rarr; {}", pk[d].species_name);
        let (actor, time) = (pk[d].index, b.time + after);
        let kind = EventKind::FormChange;
        push_event(
            b,
            pk,
            obs,
            NewEvent {
                kind,
                name: "Form Change",
                actor,
                time,
                values: vec![Value::Text(text)],
                editable: true,
            },
        );
    }
    b.round_form_animation = true;
    b.time += fc.animation_time;
    Ok(())
}
