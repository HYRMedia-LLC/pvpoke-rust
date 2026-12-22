//! Real-time battles: the battle of two players on a virtual clock, with phases, as the Training AI plays it AI
//! against AI. The step and the actions are in `realtime_step.rs`.
//!
//! The setup: `set_up` (the players, turn 1), `set_team` for each side, `set_new_pokemon` for each lead (when
//! both slots are set, each AI evaluates its matchup), then `start`, which sets the 5 s countdown and the main loop
//! (a step each 500 ms); `run_until` advances the clock. Every point where an AI acts asks the `PlayerAi` of the
//! side, player 0 first: the start, the end of a charged move while the defender lives, the end of a switch timer
//! (evaluate the matchup), each turn (the action), a charged move of the opponent (the shield), and a faint (the
//! pick, with its own WAIT_CLOCK delay; the 13 s pick window is always set and an AI answers within 7 s). The result
//! is seen from player 0: a double final faint is a loss.
//!
//! The AI runs its scenario battles on other `Battle`s, and a Pokemon keeps the arena of the battle that it joined
//! last (`Venues`).

use super::step::new_action;
use super::usemove::use_move_shielded;
use super::{ActionKind, Battle, Error, Player, Venues, simulated};
use crate::pokemon::{MoveId, Pokemon, check_moves};

/// The phase of a real-time battle. A simulated battle stays neutral.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Steps decide and resolve actions.
    #[default]
    Neutral,
    /// The 5 s before the first turn.
    Countdown,
    /// A charged move waits for its animation.
    SuspendCharged,
    /// A charged move is shown and resolves.
    Animating,
    /// A fainted Pokemon waits for its replacement.
    SuspendSwitch,
    /// All Pokemon of one side fainted.
    GameOver,
}

impl Phase {
    /// PvPoke's name of the phase.
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Neutral => "neutral",
            Phase::Countdown => "countdown",
            Phase::SuspendCharged => "suspend_charged",
            Phase::Animating => "animating",
            Phase::SuspendSwitch => "suspend_switch",
            Phase::GameOver => "game_over",
        }
    }
}

/// The result of a real-time battle, seen from player 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BattleResult {
    Win,
    Loss,
}

/// The AI of the players of a real-time battle (the Training AI), called through a type
/// parameter. Each method is the AI of `side`; the Pokemon of a side are its team. The error is the AI's own (its
/// scenario battles, an invalid AI state); it converts the battle's errors.
pub trait PlayerAi<'gm> {
    type Error: From<Error>;

    /// `EvaluateMatchup`: the Pokemon in the slot of side against the other slot.
    fn evaluate_matchup(
        &mut self,
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon<'gm>],
        side: usize,
    ) -> Result<(), Self::Error>;

    /// `DecideAction`: the action at `turn` of the Pokemon in the slot of side: a switch, a fast move or a
    /// charged move, or `None` for the fast move.
    fn decide_action(
        &mut self,
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon<'gm>],
        side: usize,
        turn: i32,
    ) -> Result<Option<ActionKind>, Self::Error>;

    /// `DecideSwitch`: the team index of the Pokemon to switch to (the faint pick).
    fn decide_switch(
        &mut self,
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon<'gm>],
        side: usize,
    ) -> Result<usize, Self::Error>;

    /// `DecideShield`: whether side shields the charged move that list Pokemon `attacker` uses against its
    /// Pokemon `defender`.
    fn decide_shield(
        &mut self,
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon<'gm>],
        side: usize,
        attacker: usize,
        defender: usize,
    ) -> Result<bool, Self::Error>;

    /// Whether the AI of side uses the WAIT_CLOCK strategy (the delay of its faint pick).
    fn wait_clock(&self, side: usize) -> bool;
}

// Timer delays of a real-time battle (ms).
const COUNTDOWN_INTERVAL: i32 = 1000;
const COUNTDOWN_START: i32 = 5;
pub(super) const INSTANT_RESOLVE_DELAY: i32 = 1000;
pub(super) const INSTANT_NEUTRAL_DELAY: i32 = 3000;
pub(super) const CHARGED_ANIMATE_DELAY: i32 = 6000;
pub(super) const CHARGED_RESOLVE_DELAY: i32 = 8000;
pub(super) const CHARGED_NEUTRAL_DELAY: i32 = 10000;
/// The forced pick after a faint.
pub(super) const FAINT_PICK_WINDOW: i32 = 13000;
/// The AI pick after a faint.
pub(super) const AI_PICK_DELAY: i32 = 500;
/// WAIT_CLOCK: floor(random * min(switch timer - 1000, 5000)) + 2000.
pub(super) const WAIT_CLOCK_MARGIN: i32 = 1000;
pub(super) const WAIT_CLOCK_MAX: i32 = 5000;
pub(super) const WAIT_CLOCK_MIN: i32 = 2000;

/// What a timer does when it fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TimerKind {
    /// The countdown interval.
    Countdown,
    /// The main loop interval: a step.
    Step,
    /// Phase animating.
    ChargedAnimate,
    /// The charged move resolves, then the AIs evaluate the matchup. A move that is not instant reads the
    /// shield decision of the defender's AI.
    ChargedResolve {
        attacker: usize,
        defender: usize,
        m: MoveId,
        read_shield: bool,
    },
    /// Phase neutral (the phase timeout).
    PhaseNeutral,
    /// The forced switch of the pick window.
    ForceSwitch,
    /// The AI pick after a faint: the switch of actor to the team index.
    QueueSwitch { actor: usize, team_index: usize },
}

/// One timer of the virtual clock: a timeout, or an interval when `interval` > 0.
#[derive(Clone, Copy, Debug)]
struct Timer {
    /// The virtual time when it fires next (ms).
    at: i32,
    /// The creation order: the tie rule at an equal time, and the id of the timer.
    seq: u32,
    interval: i32,
    kind: TimerKind,
}

/// The virtual clock. Timers fire in the order of their time, then of their creation: an interval keeps its
/// creation order when it is rescheduled, so a step of the main loop runs before a phase timeout of the same
/// time, and the countdown (created first) before the step.
#[derive(Clone, Debug, Default)]
struct Clock {
    now: i32,
    seq: u32,
    timers: Vec<Timer>,
}

impl Clock {
    /// A timer that fires at now + delay; its id.
    fn set(&mut self, kind: TimerKind, interval: i32, delay: i32) -> u32 {
        self.seq += 1;
        self.timers.push(Timer {
            at: self.now + delay,
            seq: self.seq,
            interval,
            kind,
        });
        self.seq
    }

    /// Removes a timer; an id that is not set is ignored.
    fn clear(&mut self, id: u32) {
        if let Some(i) = self.timers.iter().position(|t| t.seq == id) {
            self.timers.remove(i);
        }
    }

    /// The index of the next timer to fire.
    fn next(&self) -> Option<usize> {
        (0..self.timers.len()).min_by_key(|&i| (self.timers[i].at, self.timers[i].seq))
    }
}

/// A battle of two players on the virtual clock: the `Battle` that has the Pokemon, the players and the turn, and
/// the phases, the timers and the queued switches that a simulated battle does not have.
#[derive(Clone, Debug, Default)]
pub struct RealTimeBattle {
    pub battle: Battle,
    pub(super) phase: Phase,
    pub(super) result: Option<BattleResult>,
    clock: Clock,
    countdown: i32,
    countdown_timer: u32,
    main_loop_timer: u32,
    pub(super) phase_timeout: u32,
    /// The shield decision of the defender's AI for the charged move that waits.
    pub(super) player_use_shield: bool,
    /// The fainted actors that a suspend_switch phase waits for.
    pub(super) phase_actors: Vec<usize>,
    /// The queued actions of the players: the switches of the faint picks.
    pub(super) user_actions: Vec<usize>,
}

impl RealTimeBattle {
    /// A real-time battle on `battle`, which gives the league.
    pub fn new(battle: Battle) -> RealTimeBattle {
        RealTimeBattle {
            battle,
            ..RealTimeBattle::default()
        }
    }

    /// Whether the battle can take a setup: it has no players yet.
    pub fn is_new(&self) -> bool {
        !self.battle.real_time && self.battle.players.is_empty()
    }

    /// The setup of a real-time battle on a new battle: the two players (reset), turn 1, every list Pokemon attached to this battle.
    /// `rng` is the random source of the battle and of the AI.
    pub fn set_up(
        &mut self,
        players: [Player; 2],
        list_len: usize,
        rng: super::Mulberry32,
    ) -> Result<(), Error> {
        if !self.is_new() {
            return Err(Error::RealTime("the battle is not new"));
        }
        self.battle.real_time = true;
        self.battle.turns = 1;
        self.battle.players = players.into();
        for p in &mut self.battle.players {
            p.reset();
        }
        self.battle.venues = Venues::live(list_len);
        self.battle.rng = Some(rng);
        Ok(())
    }

    /// `Player.SetTeam` of side: the list indexes of its team, in team order.
    pub fn set_team(&mut self, pk: &mut [Pokemon], side: usize, team: Vec<usize>) {
        self.battle.players[side].set_team(pk, team);
    }

    /// The phase.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The result of a real-time battle (`None` until game over).
    pub fn result(&self) -> Option<BattleResult> {
        self.result
    }

    /// The time of the virtual clock in ms since `start` (0 before).
    pub fn now(&self) -> i32 {
        self.clock.now
    }

    /// Whether a timer is set on the virtual clock.
    pub fn pending(&self) -> bool {
        !self.clock.timers.is_empty()
    }

    /// `SetNewPokemon` of a real-time battle: list Pokemon i joins this battle, its moves are checked, it is
    /// reset as a switch after turn 1, and it goes into `slot` with the shields and the priority of the
    /// player. Whether a knockout stops the queued charged move of the opponent stays as the leads set it, as in PvPoke. When both slots are set, each slot Pokemon resets its moves and its AI evaluates the matchup
    /// (slot 0, then 1).
    pub fn set_new_pokemon<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        i: usize,
        slot: usize,
        ai: &mut A,
    ) -> Result<(), A::Error> {
        self.battle.attach(pk, i);
        check_moves(&pk[i]).map_err(Error::from)?;
        if self.battle.turns > 1 {
            let arena = self.battle.arena(pk, i);
            pk[i].reset(true, &arena).map_err(Error::from)?;
        }
        pk[i].index = slot;
        self.battle.slots[slot] = Some(i);
        self.battle.table.clear();
        let player = &self.battle.players[slot];
        pk[i].shields = player.shields;
        pk[i].starting_shields = player.shields;
        pk[i].priority = player.priority;

        if self.battle.slots[0].is_some() && self.battle.slots[1].is_some() {
            for k in 0..2 {
                let s = self.battle.slot(k);
                let arena = self.battle.arena(pk, s);
                pk[s].reset_moves(&arena);
                ai.evaluate_matchup(self, pk, k)?;
            }
        }
        Ok(())
    }

    /// `StartRealTime`: the players and every team Pokemon are reset, the slot Pokemon join this battle, each
    /// AI evaluates the matchup, the battle starts (with no "battle_start" form change); then the countdown (a
    /// 1000 ms interval) and the main loop (a 500 ms interval that steps) are set.
    pub fn start<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        ai: &mut A,
    ) -> Result<(), A::Error> {
        if !self.battle.real_time {
            return Err(Error::RealTime("the battle is not set up").into());
        }
        for side in 0..2 {
            self.battle.players[side].reset();
            for n in 0..self.battle.players[side].team.len() {
                let i = self.battle.players[side].team[n];
                let arena = self.battle.arena(pk, i);
                pk[i].full_reset(&arena).map_err(Error::from)?;
            }
        }
        for k in 0..2 {
            let i = self.battle.slots[k].ok_or(Error::NoPokemon)?;
            self.battle.attach(pk, i);
        }
        self.evaluate_ais(pk, ai)?;
        simulated::start(&mut self.battle, pk, [false; 2], &mut super::NoObserver)?;

        self.result = None;
        self.countdown = COUNTDOWN_START;
        self.phase = Phase::Countdown;
        self.clock = Clock::default();
        self.countdown_timer =
            self.clock
                .set(TimerKind::Countdown, COUNTDOWN_INTERVAL, COUNTDOWN_INTERVAL);
        self.main_loop_timer = self
            .clock
            .set(TimerKind::Step, super::TURN_MS, super::TURN_MS);
        Ok(())
    }

    /// `RunUntil`: the virtual clock goes to t (ms); every timer due at or before t fires, in the clock order.
    /// The first error stops the battle with a partial state.
    pub fn run_until<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        t: i32,
        ai: &mut A,
    ) -> Result<(), A::Error> {
        while let Some(i) = self.clock.next() {
            let tm = self.clock.timers[i];
            if tm.at > t {
                break;
            }
            self.clock.now = tm.at;
            if tm.interval > 0 {
                self.clock.timers[i].at += tm.interval;
            } else {
                self.clock.timers.remove(i);
            }
            self.fire(pk, tm.kind, ai)?;
        }
        self.clock.now = self.clock.now.max(t);
        Ok(())
    }

    /// The callback of a timer.
    fn fire<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        kind: TimerKind,
        ai: &mut A,
    ) -> Result<(), A::Error> {
        match kind {
            TimerKind::Countdown => {
                self.countdown -= 1;
                if self.countdown < 1 {
                    self.phase = Phase::Neutral;
                    self.clock.clear(self.countdown_timer);
                }
            }
            TimerKind::Step => self.step(pk, ai)?,
            TimerKind::ChargedAnimate => self.phase = Phase::Animating,
            TimerKind::ChargedResolve {
                attacker,
                defender,
                m,
                read_shield,
            } => {
                let force_shields = read_shield && self.player_use_shield;
                let obs = &mut super::NoObserver;
                let b = &mut self.battle;
                use_move_shielded(b, pk, attacker, defender, m, force_shields, obs)?;
                // Both AIs evaluate the rest of the matchup.
                if pk[defender].hp > 0 {
                    self.evaluate_ais(pk, ai)?;
                }
            }
            TimerKind::PhaseNeutral => self.phase = Phase::Neutral,
            TimerKind::ForceSwitch => self.force_switch(pk),
            TimerKind::QueueSwitch { actor, team_index } => {
                self.queue_action(pk, actor, ActionKind::Switch(team_index))
            }
        }
        Ok(())
    }

    /// A timer on the clock; its id.
    pub(super) fn set_timer(&mut self, kind: TimerKind, delay: i32) -> u32 {
        self.clock.set(kind, 0, delay)
    }

    /// Ends the main loop (game over).
    pub(super) fn stop_main_loop(&mut self) {
        let id = self.main_loop_timer;
        self.clock.clear(id);
    }

    /// The AI of player 0, then of player 1, evaluates the matchup.
    pub(super) fn evaluate_ais<'gm, A: PlayerAi<'gm>>(
        &mut self,
        pk: &mut [Pokemon<'gm>],
        ai: &mut A,
    ) -> Result<(), A::Error> {
        for side in 0..2 {
            ai.evaluate_matchup(self, pk, side)?;
        }
        Ok(())
    }

    /// `QueueAction`: a queued action of a player (the AI pick after a faint, the forced switch). It replaces
    /// the queued action of the actor, but not a queued switch unless the new action is a switch. In
    /// suspend_switch, a switch that answers the last fainted actor clears the phase timeout and resumes the
    /// battle.
    pub(super) fn queue_action(&mut self, pk: &[Pokemon], actor: usize, kind: ActionKind) {
        let is_switch = |k: ActionKind| matches!(k, ActionKind::Switch(_));
        if let Some(n) = self
            .user_actions
            .iter()
            .position(|&a| self.battle.actions[a].actor == actor)
        {
            if !is_switch(self.battle.actions[self.user_actions[n]].kind) || is_switch(kind) {
                self.user_actions.remove(n);
            } else {
                return;
            }
        }
        let priority = pk[self.battle.slot(actor)].priority;
        let a = new_action(&mut self.battle, kind, actor, priority);
        self.user_actions.push(a);

        if is_switch(kind) && self.phase == Phase::SuspendSwitch {
            let answered: usize = self
                .phase_actors
                .iter()
                .map(|&fainted| {
                    self.user_actions
                        .iter()
                        .filter(|&&a| {
                            is_switch(self.battle.actions[a].kind)
                                && self.battle.actions[a].actor == fainted
                        })
                        .count()
                })
                .sum();
            if answered == self.phase_actors.len() {
                let id = self.phase_timeout;
                self.clock.clear(id);
                self.phase = Phase::Neutral;
            }
        }
    }

    /// `forceSwitch`: at the end of the pick window, each fainted actor switches to the first living Pokemon of
    /// its team.
    fn force_switch(&mut self, pk: &[Pokemon]) {
        for k in 0..self.phase_actors.len() {
            let actor = self.phase_actors[k];
            let team = &self.battle.players[actor].team;
            if let Some(n) = team.iter().position(|&i| pk[i].hp > 0) {
                self.queue_action(pk, actor, ActionKind::Switch(n));
            }
        }
    }
}
