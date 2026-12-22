//! One turn of a simulated battle: both Pokemon decide on the state before the turn, the actions
//! that are due move from the queue to the turn, they are ordered by priority and resolved, then the time and
//! the turn advance and faints are recorded.

use super::logic::decide_action;
use super::policy::{decide_random_action, override_action};
use super::timeline::{NewEvent, push_event};
use super::usemove::{use_fast_move_silent, use_move};
use super::{
    Action, ActionKind, Battle, CHARGED_MINIGAME_TIME, ChargedMove, DecisionMethod, Error,
    EventKind, Observer, SWITCH_AFTER_CHARGED_PRIORITY, SWITCH_MARKER_TIME, TURN_MS, Value,
    charged_move_of, fast_of,
};
use crate::pokemon::{FaintSource, MoveId, MoveTags, Pokemon};

/// `step`.
pub(super) fn step<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    obs: &mut O,
) -> Result<(), Error> {
    let cell = b.cell;
    let new_turn = start_turn(b, pk, cell);
    if new_turn {
        decide_turn(b, pk, obs);
    }
    take_due_actions(b, pk, cell);
    sort_turn_actions(b);
    let turn_had_charged = resolve_turn(b, pk, obs)?;

    b.charged_last_turn = turn_had_charged;
    b.turn_actions.clear();
    advance_time(b);
    if O::EVENTS {
        push_turn_events(b, pk, obs);
    }
    end_turn(b, pk);
    obs.step(b.turns - 1, b.duration, &pk[b.cell[0]], &pk[b.cell[1]]);
    Ok(())
}

/// Clears the state of the round and reduces the cooldown of both Pokemon of `cell` (twice for the one Pokemon of a
/// mirror cell). It returns whether this step processes a new turn.
pub(super) fn start_turn(b: &mut Battle, pk: &mut [Pokemon], cell: [usize; 2]) -> bool {
    b.round_charged_move_used = 0;
    b.round_shield_used = false;
    b.round_form_animation = false;
    let new_turn = b.turns > b.last_processed_turn;
    if new_turn {
        b.turn_actions.clear();
    }
    for i in cell {
        let p = &mut pk[i];
        p.cooldown = (p.cooldown - TURN_MS).max(0);
        p.charged_moves_only = false;
        if new_turn {
            p.has_acted = false;
        }
    }
    new_turn
}

/// Both Pokemon decide before anything resolves (slot 0 first: the battle logic has side effects). The cooldowns
/// are set after the decisions, which read them.
fn decide_turn<O: Observer>(b: &mut Battle, pk: &mut [Pokemon], obs: &mut O) {
    let mut cooldowns = b.cell.map(|i| pk[i].cooldown);
    for (side, cooldown) in cooldowns.iter_mut().enumerate() {
        let (p, o) = (b.cell[side], b.cell[1 - side]);
        if *cooldown != 0 || pk[p].has_acted {
            continue;
        }
        let ai = get_turn_action_ready(b, pk, p, o);
        // Only allow 0 turn switches after a Charged Attack sequence.
        if b.charged_last_turn || pk[p].hp <= 0 || pk[o].hp <= 0 {
            continue;
        }
        match b.actions[ai].kind {
            ActionKind::Fast => {
                if pk[p].charged_moves_only {
                    continue;
                }
                *cooldown += pk[p].mv(fast_of(&pk[p])).cooldown();
                if O::TAPS {
                    let tap = vec![Value::Int(2), Value::Int(0)];
                    let kind = EventKind::TapInteraction;
                    push_event(
                        b,
                        pk,
                        obs,
                        NewEvent {
                            kind,
                            name: "Tap",
                            actor: pk[p].index,
                            time: b.time,
                            values: tap,
                            editable: true,
                        },
                    );
                }
            }
            ActionKind::Charged(_) => *cooldown += TURN_MS,
            ActionKind::Switch(_) => unreachable!("a switch in a simulated battle"),
        }
        b.queued.push(ai);
    }
    pk[b.cell[0]].cooldown = cooldowns[0];
    pk[b.cell[1]].cooldown = cooldowns[1];
}

/// Moves the actions that are due from the queue to the turn (floating fast moves resolve after a charged move).
/// `cell` has the Pokemon of each slot.
pub(super) fn take_due_actions(b: &mut Battle, pk: &[Pokemon], cell: [usize; 2]) {
    let mut keep = 0;
    for i in 0..b.queued.len() {
        let ai = b.queued[i];
        let a = b.actions[ai];
        let since = (b.turns - a.turn) * TURN_MS;
        let due = match a.kind {
            ActionKind::Fast => {
                let actor = &pk[cell[a.actor]];
                since >= actor.mv(fast_of(actor)).cooldown() - TURN_MS
                    || b.charged_last_turn && a.turn < b.turns
            }
            ActionKind::Charged(_) => since >= 0,
            ActionKind::Switch(_) => {
                // Floating fast moves resolve before a 0 turn switch after a charged move.
                if b.charged_last_turn {
                    b.actions[ai].priority -= SWITCH_AFTER_CHARGED_PRIORITY;
                }
                true
            }
        };
        if due {
            b.turn_actions.push(ai);
        } else {
            b.queued[keep] = ai;
            keep += 1;
        }
    }
    b.queued.truncate(keep);
}

/// Priority order, highest first; ties keep the queue order (a stable insertion sort).
pub(super) fn sort_turn_actions(b: &mut Battle) {
    for i in 1..b.turn_actions.len() {
        let mut j = i;
        while j > 0
            && b.actions[b.turn_actions[j]].priority > b.actions[b.turn_actions[j - 1]].priority
        {
            b.turn_actions.swap(j, j - 1);
            j -= 1;
        }
    }
}

/// Resolves the actions of the turn and returns whether one was a charged move. `turn_actions` can grow while
/// this runs (the Gulp Missile goes in at `action_index`).
fn resolve_turn<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    obs: &mut O,
) -> Result<bool, Error> {
    let mut turn_had_charged = false;
    b.action_index = 0;
    while b.action_index < b.turn_actions.len() {
        let ai = b.turn_actions[b.action_index];
        b.action_index += 1;
        let actor = b.actions[ai].actor;
        let (p, o) = (b.cell[actor], b.cell[if actor == 0 { 1 } else { 0 }]);
        turn_had_charged |= matches!(b.actions[ai].kind, ActionKind::Charged(_));
        validate(b, pk, ai, p, o)?;
        process_action(b, pk, ai, p, o, obs)?;
    }
    Ok(turn_had_charged)
}

/// Marks an action valid when list Pokemon p can do it now against o.
#[inline]
pub(super) fn validate(
    b: &mut Battle,
    pk: &[Pokemon],
    ai: usize,
    p: usize,
    o: usize,
) -> Result<(), Error> {
    let fainted_by_charged = pk[p].hp < 1 && pk[p].faint_source == Some(FaintSource::Charged);
    match b.actions[ai].kind {
        ActionKind::Fast => {
            b.actions[ai].valid = pk[o].hp >= 1 && !fainted_by_charged;
        }
        ActionKind::Charged(c) => {
            let m = charged_move_of(&pk[p], c);
            if m.is_some_and(|m| pk[p].energy >= pk[p].mv(m).energy()) {
                b.actions[ai].valid = true;
            }
            // Knocked out by a priority move.
            if b.use_priority && fainted_by_charged {
                let m = m.ok_or(Error::NoMove)?;
                if !pk[p].mv(m).tags.has(MoveTags::IGNORES_FAINT) {
                    b.actions[ai].valid = false;
                }
            }
        }
        ActionKind::Switch(_) => {
            let timer = b.players[pk[p].index].switch_timer;
            if pk[p].cooldown == 0 && timer == 0 || pk[p].hp < 1 {
                b.actions[ai].valid = true;
            }
        }
    }
    Ok(())
}

/// The time and the turn after the actions of a turn.
pub(super) fn advance_time(b: &mut Battle) {
    if b.round_charged_move_used == 0 {
        b.time += TURN_MS;
        b.display_time += TURN_MS;
    } else if b.round_shield_used {
        b.time += CHARGED_MINIGAME_TIME * (b.round_charged_move_used - 1);
    } else {
        b.time += CHARGED_MINIGAME_TIME;
    }
    b.duration = b.time;
    b.last_processed_turn = b.turns;
    b.turns += 1;
}

/// The events at the end of a turn: the switch marker once 45 seconds have passed, and the faints.
fn push_turn_events<O: Observer>(b: &mut Battle, pk: &[Pokemon], obs: &mut O) {
    if b.display_time >= SWITCH_MARKER_TIME && !b.switch_marked {
        let (kind, name) = (EventKind::SwitchAvailable, "Switch Available (45 seconds)");
        push_event(
            b,
            pk,
            obs,
            NewEvent {
                kind,
                name,
                actor: 0,
                time: b.time,
                values: Vec::new(),
                editable: true,
            },
        );
        b.switch_marked = true;
    }
    for p in b.cell.map(|i| &pk[i]) {
        if p.hp <= 0 {
            let kind = EventKind::Faint;
            push_event(
                b,
                pk,
                obs,
                NewEvent {
                    kind,
                    name: "Faint",
                    actor: p.index,
                    time: b.time,
                    values: Vec::new(),
                    editable: true,
                },
            );
        }
    }
}

/// The turns of the faints, and the cooldown after a charged move or a form change animation.
fn end_turn(b: &mut Battle, pk: &mut [Pokemon]) {
    for (side, i) in b.cell.into_iter().enumerate() {
        let p = &mut pk[i];
        if p.hp <= 0 && b.turns_to_win[side] == 0 {
            b.turns_to_win[side] = b.turns;
        }
        if b.round_charged_move_used > 0 || b.round_form_animation {
            p.cooldown = TURN_MS;
        }
    }
}

/// `NewAction`: a new action in the battle's pool; its index.
pub(super) fn new_action(b: &mut Battle, kind: ActionKind, actor: usize, priority: i32) -> usize {
    b.actions.push(Action {
        kind,
        actor,
        turn: b.turns,
        priority,
        valid: false,
        processed: false,
    });
    b.actions.len() - 1
}

/// `getTurnAction` when `pk[p].cooldown == 0 && !pk[p].has_acted`: the forced action of the policy, else the action
/// of the decision method.
#[inline]
fn get_turn_action_ready(b: &mut Battle, pk: &mut [Pokemon], p: usize, o: usize) -> usize {
    pk[p].has_acted = true;
    let (actor, priority) = (pk[p].index, pk[p].priority);
    let forced = b.policy.as_ref().and_then(|_| override_action(b, &pk[p]));
    match forced.or_else(|| decided_slot(b, pk, p, o)) {
        Some(slot) => {
            let kind = ActionKind::Charged(ChargedMove::Slot(slot));
            let ai = new_action(b, kind, actor, priority);
            let a = &mut b.actions[ai];
            a.priority += 10;
            if pk[p].stats.atk > pk[o].stats.atk {
                a.priority += 1;
            }
            ai
        }
        None => new_action(b, ActionKind::Fast, actor, priority),
    }
}

/// The charged slot that the decision method chooses. It does not call `decide_action` when no charged move is ready.
#[inline]
fn decided_slot(b: &mut Battle, pk: &mut [Pokemon], p: usize, o: usize) -> Option<usize> {
    let chosen = match b.decision_method {
        DecisionMethod::Default => {
            let qp = &pk[p];
            if qp.farm_energy
                || qp.active_charged_moves.is_empty()
                || qp
                    .fastest_charged_move
                    .is_some_and(|f| qp.energy < qp.mv(f).energy())
            {
                None
            } else {
                decide_action(b, pk, p, o)
            }
        }
        DecisionMethod::Random => decide_random_action(b, pk, p, o),
    };
    chosen.map(|m| slot_of_move(&pk[p], m))
}

/// The charged slot of p that holds the move m that the battle logic decided.
fn slot_of_move(p: &Pokemon, m: MoveId) -> usize {
    p.charged_moves
        .iter()
        .position(|c| c == Some(m))
        .expect("the battle logic decides a selected charged move")
}

/// `processAction`: resolves a valid action that has not resolved.
fn process_action<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    ai: usize,
    p: usize,
    o: usize,
    obs: &mut O,
) -> Result<(), Error> {
    obs.action(&b.actions[ai]);
    let a = b.actions[ai];
    if !a.valid || a.processed {
        return Ok(());
    }
    b.actions[ai].processed = true;
    match a.kind {
        ActionKind::Fast => {
            let m = fast_of(&pk[p]);
            if !O::EVENTS {
                use_fast_move_silent(b, pk, p, o, m, obs)
            } else {
                use_move(b, pk, p, o, m, obs)
            }
        }
        ActionKind::Charged(c) => {
            let m = charged_move_of(&pk[p], c).ok_or(Error::NoMove)?;
            if pk[p].energy >= pk[p].mv(m).energy() {
                use_move(b, pk, p, o, m, obs)?;
                b.round_charged_move_used += 1;
            }
            Ok(())
        }
        ActionKind::Switch(_) => unreachable!("a switch in a simulated battle"),
    }
}
