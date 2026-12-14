//! One turn of a simulated battle: both Pokemon decide on the state before the turn, the actions
//! that are due move from the queue to the turn, they are ordered by priority and resolved, then the time and
//! the turn advance and faints are recorded.

use super::{
    ActionKind, Battle, CHARGED_MINIGAME_TIME, ChargedMove, DecisionMethod, Error, EventKind,
    Observer, SWITCH_MARKER_TIME, TURN_MS, Value, charged_move_of, fast_of,
};
use crate::pokemon::{FaintSource, MoveTags, Pokemon};

impl Battle {
    /// `step`.
    pub(super) fn step<O: Observer>(
        &mut self,
        pk: &mut [Pokemon],
        obs: &mut O,
    ) -> Result<(), Error> {
        self.round_charged_move_used = 0;
        self.round_shield_used = false;
        self.round_form_animation = false;
        let new_turn = self.turns > self.last_processed_turn;
        if new_turn {
            self.turn_actions.clear();
        }

        // Reduce the cooldown of both Pokemon (twice for the one Pokemon of a mirror cell).
        for side in 0..2 {
            let p = &mut pk[self.cell[side]];
            p.cooldown = (p.cooldown - TURN_MS).max(0);
            p.charged_moves_only = false;
            if new_turn {
                p.has_acted = false;
            }
        }

        let charged_last_turn = self.charged_last_turn;
        let mut cooldowns = [pk[self.cell[0]].cooldown, pk[self.cell[1]].cooldown];

        // Both Pokemon decide before anything resolves (slot 0 first: the battle logic has side effects).
        if new_turn {
            for (side, cooldown) in cooldowns.iter_mut().enumerate() {
                let (p, o) = (self.cell[side], self.cell[1 - side]);
                if *cooldown != 0 || pk[p].has_acted {
                    continue;
                }
                let ai = self.get_turn_action_ready(pk, p, o);
                // Only allow 0 turn switches after a Charged Attack sequence.
                if charged_last_turn {
                    continue;
                }
                if pk[p].hp > 0 && pk[o].hp > 0 {
                    let valid = match self.actions[ai].kind {
                        ActionKind::Fast => {
                            let valid = !pk[p].charged_moves_only;
                            if valid {
                                *cooldown += pk[p].mv(fast_of(&pk[p])).cooldown();
                                if O::EVENTS {
                                    let tap = vec![Value::Int(2), Value::Int(0)];
                                    let kind = EventKind::TapInteraction;
                                    self.push_event(
                                        pk,
                                        obs,
                                        kind,
                                        "Tap",
                                        pk[p].index,
                                        self.time,
                                        tap,
                                        true,
                                    );
                                }
                            }
                            valid
                        }
                        ActionKind::Charged(_) => {
                            *cooldown += TURN_MS;
                            true
                        }
                        ActionKind::Switch(_) => unreachable!("a switch in a simulated battle"),
                    };
                    if valid {
                        self.queued.push(ai);
                    }
                }
            }
        }

        // The cooldowns are set after the decisions, which read them.
        pk[self.cell[0]].cooldown = cooldowns[0];
        pk[self.cell[1]].cooldown = cooldowns[1];

        // Take the actions that are due from the queue (floating fast moves resolve after a charged move).
        let mut keep = 0;
        for i in 0..self.queued.len() {
            let ai = self.queued[i];
            let a = self.actions[ai];
            let since = (self.turns - a.turn) * TURN_MS;
            let valid = match a.kind {
                ActionKind::Fast => {
                    let actor = &pk[self.cell[a.actor]];
                    since >= actor.mv(fast_of(actor)).cooldown() - TURN_MS
                        || charged_last_turn && a.turn < self.turns
                }
                ActionKind::Charged(_) => since >= 0,
                ActionKind::Switch(_) => unreachable!("a switch in a simulated battle"),
            };
            if valid {
                self.turn_actions.push(ai);
            } else {
                self.queued[keep] = ai;
                keep += 1;
            }
        }
        self.queued.truncate(keep);

        // Priority order, highest first; ties keep the queue order (a stable insertion sort).
        for i in 1..self.turn_actions.len() {
            let mut j = i;
            while j > 0
                && self.actions[self.turn_actions[j]].priority
                    > self.actions[self.turn_actions[j - 1]].priority
            {
                self.turn_actions.swap(j, j - 1);
                j -= 1;
            }
        }

        // Resolve. turn_actions can grow while this runs (the Gulp Missile goes in at action_index).
        let mut turn_had_charged = false;
        self.action_index = 0;
        while self.action_index < self.turn_actions.len() {
            let ai = self.turn_actions[self.action_index];
            self.action_index += 1;
            let actor = self.actions[ai].actor;
            let (p, o) = (self.cell[actor], self.cell[if actor == 0 { 1 } else { 0 }]);
            let fainted_by_charged =
                pk[p].hp < 1 && pk[p].faint_source == Some(FaintSource::Charged);
            match self.actions[ai].kind {
                ActionKind::Fast => {
                    self.actions[ai].valid = pk[o].hp >= 1 && !fainted_by_charged;
                }
                ActionKind::Charged(c) => {
                    turn_had_charged = true;
                    let m = charged_move_of(&pk[p], c);
                    if m.is_some_and(|m| pk[p].energy >= pk[p].mv(m).energy()) {
                        self.actions[ai].valid = true;
                    }
                    // Knocked out by a priority move.
                    if self.use_priority && fainted_by_charged {
                        let m = m.ok_or(Error::NoMove)?;
                        if !pk[p].mv(m).tags.has(MoveTags::IGNORES_FAINT) {
                            self.actions[ai].valid = false;
                        }
                    }
                }
                ActionKind::Switch(_) => unreachable!("a switch in a simulated battle"),
            }
            self.process_action(pk, ai, p, o, obs)?;
        }

        self.charged_last_turn = turn_had_charged;
        self.turn_actions.clear();

        if self.round_charged_move_used == 0 {
            self.time += TURN_MS;
            self.display_time += TURN_MS;
        } else if self.round_shield_used {
            self.time += CHARGED_MINIGAME_TIME * (self.round_charged_move_used - 1);
        } else {
            self.time += CHARGED_MINIGAME_TIME;
        }

        self.duration = self.time;
        self.last_processed_turn = self.turns;
        self.turns += 1;

        // The switch marker once 45 seconds have passed.
        if O::EVENTS && self.display_time >= SWITCH_MARKER_TIME && !self.switch_marked {
            let name = "Switch Available (45 seconds)";
            self.push_event(
                pk,
                obs,
                EventKind::SwitchAvailable,
                name,
                0,
                self.time,
                Vec::new(),
                true,
            );
            self.switch_marked = true;
        }

        // Faints, and the cooldown after a charged move or a form change animation.
        for side in 0..2 {
            if O::EVENTS && pk[self.cell[side]].hp <= 0 {
                let actor = pk[self.cell[side]].index;
                self.push_event(
                    pk,
                    obs,
                    EventKind::Faint,
                    "Faint",
                    actor,
                    self.time,
                    Vec::new(),
                    true,
                );
            }
            let p = &mut pk[self.cell[side]];
            if p.hp <= 0 && self.turns_to_win[side] == 0 {
                self.turns_to_win[side] = self.turns;
            }
            if self.round_charged_move_used > 0 || self.round_form_animation {
                p.cooldown = TURN_MS;
            }
        }

        obs.step(
            self.turns - 1,
            self.duration,
            &pk[self.cell[0]],
            &pk[self.cell[1]],
        );
        Ok(())
    }

    /// `getTurnAction` when `pk[p].cooldown == 0 && !pk[p].has_acted`: skips calling `decide_action` when no
    /// charged move is ready under the default decision method.
    #[inline]
    fn get_turn_action_ready(&mut self, pk: &mut [Pokemon], p: usize, o: usize) -> usize {
        pk[p].has_acted = true;
        let (actor, priority) = (pk[p].index, pk[p].priority);
        let chosen_slot = if self.decision_method == DecisionMethod::Default {
            let qp = &pk[p];
            if qp.farm_energy
                || qp.active_charged_moves.is_empty()
                || qp
                    .fastest_charged_move
                    .is_some_and(|f| qp.energy < qp.mv(f).energy())
            {
                None
            } else {
                self.decide_action(pk, p, o).map(|m| {
                    pk[p]
                        .charged_moves
                        .iter()
                        .position(|c| c == Some(m))
                        .expect("the battle logic decides a selected charged move")
                })
            }
        } else {
            self.choose_charged_slot(pk, p, o)
        };
        match chosen_slot {
            Some(slot) => {
                let ai = self.new_action(
                    ActionKind::Charged(ChargedMove::Slot(slot)),
                    actor,
                    priority,
                );
                let a = &mut self.actions[ai];
                a.priority += 10;
                if pk[p].stats.atk > pk[o].stats.atk {
                    a.priority += 1;
                }
                ai
            }
            None => self.new_action(ActionKind::Fast, actor, priority),
        }
    }

    #[cold]
    fn choose_charged_slot(&mut self, pk: &mut [Pokemon], p: usize, o: usize) -> Option<usize> {
        let mv = match self.decision_method {
            DecisionMethod::Default => self.decide_action(pk, p, o),
            DecisionMethod::Random => self.decide_random_action(pk, p, o),
        };
        mv.map(|m| {
            pk[p]
                .charged_moves
                .iter()
                .position(|c| c == Some(m))
                .expect("the battle logic decides a selected charged move")
        })
    }

    /// `processAction`: resolves a valid action that has not resolved.
    fn process_action<O: Observer>(
        &mut self,
        pk: &mut [Pokemon],
        ai: usize,
        p: usize,
        o: usize,
        obs: &mut O,
    ) -> Result<(), Error> {
        obs.action(&self.actions[ai]);
        let a = self.actions[ai];
        if !a.valid || a.processed {
            return Ok(());
        }
        self.actions[ai].processed = true;
        match a.kind {
            ActionKind::Fast => {
                let m = fast_of(&pk[p]);
                if !O::EVENTS {
                    self.use_fast_move_silent(pk, p, o, m, obs)
                } else {
                    self.use_move(pk, p, o, m, obs)
                }
            }
            ActionKind::Charged(c) => {
                let m = charged_move_of(&pk[p], c).ok_or(Error::NoMove)?;
                if pk[p].energy >= pk[p].mv(m).energy() {
                    self.use_move(pk, p, o, m, obs)?;
                    self.round_charged_move_used += 1;
                }
                Ok(())
            }
            ActionKind::Switch(_) => unreachable!("a switch in a simulated battle"),
        }
    }
}
