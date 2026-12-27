//! The step and the actions of a real-time battle: the simulated step plus the switch timers, the phases, the
//! switches and the end of the battle.

use super::realtime::{
    AI_PICK_DELAY, CHARGED_ANIMATE_DELAY, CHARGED_NEUTRAL_DELAY, CHARGED_RESOLVE_DELAY,
    FAINT_PICK_WINDOW, INSTANT_NEUTRAL_DELAY, INSTANT_RESOLVE_DELAY, TimerKind, WAIT_CLOCK_MARGIN,
    WAIT_CLOCK_MAX, WAIT_CLOCK_MIN,
};
use super::step::{
    advance_time, new_action, sort_turn_actions, start_turn, take_due_actions, validate,
};
use super::usemove::use_move_shielded;
use super::{
    ActionKind, BattleResult, Error, NoObserver, Phase, PlayerAi, RealTimeBattle, TURN_MS,
    charged_move_of, fast_of,
};
use crate::pokemon::{MoveTags, Pokemon};

impl RealTimeBattle {
    /// `stepRealTime`: the switch timers count down (also outside the neutral phase); in the neutral phase both
    /// Pokemon decide (each with its AI; a fainted Pokemon takes its queued switch), the actions that are due move
    /// from the queue to the turn and resolve in priority order (a charged move starts a phase and resolves in a
    /// timer); then the time and the turn advance, and a faint suspends the battle for the picks or ends it.
    pub(super) fn step<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        ai: &mut A,
    ) -> Result<(), A::Error> {
        let cell = [self.battle.slot(0), self.battle.slot(1)];
        let new_turn = start_turn(&mut self.battle, pk, cell);
        // The switch timers count down for both players, also outside the neutral phase.
        for side in 0..2 {
            self.decrement_switch_timer(pk, side, ai)?;
        }
        if self.phase != Phase::Neutral {
            return Ok(());
        }
        if new_turn {
            self.decide(pk, cell, ai)?;
        }
        take_due_actions(&mut self.battle, pk, cell);
        sort_turn_actions(&mut self.battle);

        self.battle.action_index = 0;
        while self.battle.action_index < self.battle.turn_actions.len() {
            // Return here when the battle is suspended.
            if self.phase != Phase::Neutral {
                return Ok(());
            }
            let a = self.battle.turn_actions[self.battle.action_index];
            self.battle.action_index += 1;
            let actor = self.battle.actions[a].actor;
            let p = self.battle.slot(actor);
            let o = self.battle.slot(if actor == 0 { 1 } else { 0 });
            validate(&mut self.battle, pk, a, p, o)?;
            self.process_real_time_action(pk, a, p, o, ai)?;
        }

        let b = &mut self.battle;
        let actions = &b.actions;
        b.charged_last_turn = b
            .turn_actions
            .iter()
            .any(|&a| matches!(actions[a].kind, ActionKind::Charged(_)));
        b.turn_actions.clear();
        self.user_actions.clear();
        advance_time(b);
        self.resolve_faints(pk, ai)
    }

    /// Both Pokemon decide on a new turn, on the state before it: their cooldowns change after both decisions.
    fn decide<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        slots: [usize; 2],
        ai: &mut A,
    ) -> Result<(), A::Error> {
        let charged_last_turn = self.battle.charged_last_turn;
        let mut cooldowns = slots.map(|s| pk[s].cooldown);
        for (k, cooldown) in cooldowns.iter_mut().enumerate() {
            let (p, o) = (slots[k], slots[1 - k]);
            let Some(a) = self.real_time_turn_action(pk, p, o, ai)? else {
                continue;
            };
            let kind = self.battle.actions[a].kind;
            // Only a switch acts without a turn of delay after a charged move, and only a switch acts after a faint.
            if !matches!(kind, ActionKind::Switch(_))
                && (charged_last_turn || pk[p].hp <= 0 || pk[o].hp <= 0)
            {
                continue;
            }
            match kind {
                ActionKind::Fast if pk[p].charged_moves_only => continue,
                ActionKind::Fast => *cooldown += pk[p].mv(fast_of(&pk[p])).cooldown(),
                ActionKind::Charged(_) => *cooldown += TURN_MS,
                ActionKind::Switch(_) => {}
            }
            self.battle.queued.push(a);
        }
        for (s, cooldown) in slots.into_iter().zip(cooldowns) {
            pk[s].cooldown = cooldown;
        }
        Ok(())
    }

    /// The faints of the turn, which suspend the battle for the picks or end it, and the cooldown after a charged
    /// move or a form change animation.
    fn resolve_faints<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        ai: &mut A,
    ) -> Result<(), A::Error> {
        let b = &mut self.battle;
        let mut fainted = [0usize; 2];
        let mut n = 0;
        for k in 0..2 {
            let s = b.slot(k);
            if pk[s].hp <= 0 {
                if b.turns_to_win[k] == 0 {
                    b.turns_to_win[k] = b.turns;
                }
                fainted[n] = pk[s].index;
                n += 1;
            }
            if b.round_charged_move_used > 0 || b.round_form_animation {
                pk[s].cooldown = TURN_MS;
            }
        }
        if n == 0 || self.phase != Phase::Neutral {
            return Ok(());
        }
        let remaining = [0, 1].map(|side| self.battle.players[side].remaining_pokemon(pk));
        if remaining[0] > 0 && remaining[1] > 0 {
            self.suspend_switch(pk, &fainted[..n], ai)?;
        } else {
            self.phase = Phase::GameOver;
            // A double final faint is a loss for player 0.
            self.result = Some(if remaining[0] > remaining[1] {
                BattleResult::Win
            } else {
                BattleResult::Loss
            });
            self.stop_main_loop();
        }
        // A faint clears the action queue.
        self.battle.turn_actions.clear();
        self.battle.queued.clear();
        Ok(())
    }

    /// `DecrementSwitchTimer`: the switch timer of side goes down by one turn, not below 0; when it ends in this
    /// step, the AI of side evaluates the matchup.
    fn decrement_switch_timer<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        side: usize,
        ai: &mut A,
    ) -> Result<(), A::Error> {
        let p = &mut self.battle.players[side];
        let evaluate = p.switch_timer <= TURN_MS && p.switch_timer > 0;
        p.switch_timer = (p.switch_timer - TURN_MS).max(0);
        if evaluate {
            ai.evaluate_matchup(self, pk, side)?;
        }
        Ok(())
    }

    /// `suspendSwitch`: phase suspend_switch until every fainted actor has queued a switch; the forced switch
    /// fires after the 13 s pick window. The slot Pokemon have no cooldown. Each fainted actor picks with its
    /// AI (actor order) and queues the switch 500 ms later, or after the WAIT_CLOCK delay (one draw) while its
    /// switch timer runs and it has more than 1 Pokemon left.
    fn suspend_switch<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        fainted: &[usize],
        ai: &mut A,
    ) -> Result<(), A::Error> {
        self.phase = Phase::SuspendSwitch;
        self.phase_actors.clear();
        self.phase_actors.extend_from_slice(fainted);
        self.phase_timeout = self.set_timer(TimerKind::ForceSwitch, FAINT_PICK_WINDOW);
        for k in 0..2 {
            let s = self.battle.slot(k);
            pk[s].cooldown = 0;
        }
        for &actor in fainted {
            let team_index = ai.decide_switch(self, pk, actor)?;
            let mut wait = AI_PICK_DELAY;
            let p = &self.battle.players[actor];
            if ai.wait_clock(actor) && p.switch_timer > 0 && p.remaining_pokemon(pk) > 1 {
                let window = (p.switch_timer - WAIT_CLOCK_MARGIN).min(WAIT_CLOCK_MAX);
                wait = (self.battle.random() * f64::from(window)).floor() as i32 + WAIT_CLOCK_MIN;
            }
            self.set_timer(TimerKind::QueueSwitch { actor, team_index }, wait);
        }
        Ok(())
    }

    /// `realTimeTurnAction`: list Pokemon p with no cooldown that has not acted decides with the AI of its side
    /// while it has HP; a fainted Pokemon takes the first queued action of its side. Without a decision it
    /// uses its fast move. A charged action gets 10 more priority (1 more when its attack is higher), a switch
    /// 20 more. `None` when p does not act.
    fn real_time_turn_action<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        p: usize,
        o: usize,
        ai: &mut A,
    ) -> Result<Option<usize>, A::Error> {
        if pk[p].cooldown != 0 || pk[p].has_acted {
            return Ok(None);
        }
        let side = pk[p].index;
        let mut action = None;
        if pk[p].hp > 0 {
            pk[p].has_acted = true;
            let turn = self.battle.turns;
            if let Some(kind) = ai.decide_action(self, pk, side, turn)? {
                action = Some(new_action(&mut self.battle, kind, side, pk[p].priority));
            }
        } else {
            // The first queued action of this Pokemon (has_acted stops the search).
            for n in 0..self.user_actions.len() {
                let ua = self.user_actions[n];
                if self.battle.actions[ua].actor != side || pk[p].has_acted {
                    continue;
                }
                action = Some(ua);
                self.battle.actions[ua].priority = pk[p].priority;
                if let ActionKind::Charged(c) = self.battle.actions[ua].kind {
                    let m = charged_move_of(&pk[p], c).ok_or(Error::NoMove)?;
                    if pk[p].energy < pk[p].mv(m).energy() {
                        action = None;
                    }
                }
                pk[p].has_acted = true;
            }
        }

        let a = match action {
            Some(a) => a,
            None => new_action(&mut self.battle, ActionKind::Fast, side, pk[p].priority),
        };
        match self.battle.actions[a].kind {
            ActionKind::Charged(_) => {
                self.battle.actions[a].priority += 10;
                if pk[p].stats.atk > pk[o].stats.atk {
                    self.battle.actions[a].priority += 1;
                }
            }
            ActionKind::Switch(_) => self.battle.actions[a].priority += 20,
            ActionKind::Fast => {}
        }
        Ok(Some(a))
    }

    /// `processRealTimeAction`: resolves a valid action that has not resolved. A charged move does not resolve
    /// at once: it starts a phase on the clock. An instant move resolves after 1000 ms and the phase ends after
    /// 3000 ms; any other charged move: the defender's AI decides the shield at once, the animation starts after
    /// 6000 ms, the move resolves after 8000 ms and the phase ends after 10000 ms. When the other Pokemon also
    /// acts this turn, the turn counter goes back by one so the turn continues after the phase.
    fn process_real_time_action<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        ai_index: usize,
        p: usize,
        o: usize,
        ai: &mut A,
    ) -> Result<(), A::Error> {
        let a = self.battle.actions[ai_index];
        if !a.valid || a.processed {
            return Ok(());
        }
        self.battle.actions[ai_index].processed = true;
        match a.kind {
            ActionKind::Fast => {
                let m = fast_of(&pk[p]);
                use_move_shielded(&mut self.battle, pk, p, o, m, false, &mut NoObserver)?;
            }
            ActionKind::Charged(c) => {
                let m = charged_move_of(&pk[p], c).ok_or(Error::NoMove)?;
                if pk[p].energy >= pk[p].mv(m).energy() {
                    if self.phase != Phase::SuspendCharged {
                        let actor = pk[p].index;
                        let continue_same_turn = self.battle.turn_actions.iter().any(|&x| {
                            let x = &self.battle.actions[x];
                            matches!(x.kind, ActionKind::Charged(_) | ActionKind::Fast)
                                && x.actor != actor
                        });
                        if continue_same_turn {
                            self.battle.turns -= 1;
                        }
                        let resolve = |read_shield| TimerKind::ChargedResolve {
                            attacker: p,
                            defender: o,
                            m,
                            read_shield,
                        };
                        if pk[p].mv(m).tags.has(MoveTags::INSTANT) {
                            self.phase = Phase::Animating;
                            self.set_timer(resolve(false), INSTANT_RESOLVE_DELAY);
                            self.phase_timeout =
                                self.set_timer(TimerKind::PhaseNeutral, INSTANT_NEUTRAL_DELAY);
                        } else {
                            self.phase = Phase::SuspendCharged;
                            self.player_use_shield = false;
                            let side = pk[o].index;
                            self.player_use_shield = ai.decide_shield(self, pk, side, p, o)?;
                            self.set_timer(TimerKind::ChargedAnimate, CHARGED_ANIMATE_DELAY);
                            self.set_timer(resolve(true), CHARGED_RESOLVE_DELAY);
                            self.phase_timeout =
                                self.set_timer(TimerKind::PhaseNeutral, CHARGED_NEUTRAL_DELAY);
                        }
                    }
                    self.battle.round_charged_move_used += 1;
                }
            }
            ActionKind::Switch(n) => self.process_switch(pk, n, p, o, ai)?,
        }
        Ok(())
    }

    /// `processSwitch`: the switch of list Pokemon p to team member n of its side. A living Pokemon that switches
    /// out starts its player's switch timer, loses its stat stages except the native ones of its form, keeps its
    /// HP and energy as start values and goes back to its original form (a form change that resets on a switch).
    /// After a faint the opponent gets a 500 ms cooldown. The new Pokemon enters through `set_new_pokemon`. A team
    /// index outside the team does nothing.
    fn process_switch<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        n: usize,
        p: usize,
        o: usize,
        ai: &mut A,
    ) -> Result<(), A::Error> {
        let side = pk[p].index;
        let Some(&new) = self.battle.players[side].team.get(n) else {
            return Ok(());
        };
        if pk[p].hp > 0 {
            self.battle.players[side].start_switch_timer();
            let q = &mut pk[p];
            q.stat_buffs = [0, 0];
            q.start_stat_buffs = [0, 0];
            q.set_start_hp(q.hp);
            q.set_start_energy(q.energy);
            if let Some(fc) = q.form_change
                && q.active_form_id != q.original_form_id
                && fc.reset_on_switch
            {
                q.start_form_id = Some(q.original_form_id);
                let original = q.original_form_id;
                let arena = self.battle.arena(pk, p);
                pk[p].change_form(original, &arena).map_err(Error::from)?;
            } else {
                q.apply_stat_buffs(q.native_stat_buffs);
            }
        } else {
            pk[o].cooldown = TURN_MS;
        }
        self.set_new_pokemon(pk, new, side, ai)
    }
}
