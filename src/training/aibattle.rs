//! One real-time battle of two teams, each played by a Training AI. Both sides get the setup of the AI side of PvPoke's
//! Train page.

use super::{Ai, Archetype, Error};
use crate::battle::{
    self, ActionKind, Battle, BattleResult, Mulberry32, PLAYER_SHIELDS, Player, PlayerAi,
    RealTimeBattle,
};
use crate::pokemon::Pokemon;

/// The default safety cap of an AI battle in ms of virtual time.
pub const DEFAULT_MAX_TIME: i32 = 1_800_000;

/// The setup of one AI-vs-AI battle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiBattle {
    /// The list indexes of the Pokemon of each side in team order; the first one leads. The Pokemon of side i
    /// have index i and are new: built on the arena of the battle and not used in an earlier battle.
    /// The start gives each one 2 shields.
    pub teams: [Vec<usize>; 2],
    /// The AI levels of the two sides (an index into the archetypes; 3 is Champion).
    pub levels: [usize; 2],
    /// The side with CMP priority (priority 1, the other side 0). The Train page alternates it for each battle.
    pub priority: usize,
    /// The seed of the battle's random source (mulberry32).
    pub seed: u32,
    /// The safety cap in ms of virtual time.
    pub max_time: i32,
}

/// The end state of an AI battle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiBattleResult {
    /// The side with Pokemon left; `None` when the last Pokemon of both sides faint in the same step.
    pub winner: Option<usize>,
    /// The battle result seen from player 0; a double final faint is a loss.
    pub result: Option<BattleResult>,
    /// The Pokemon with HP left on each side.
    pub remaining: [usize; 2],
    /// The HP and the maximum HP of each team Pokemon at the end, in team order.
    pub hp: [Vec<i32>; 2],
    pub max_hp: [Vec<i32>; 2],
    /// The shields that each side used, and the shields that each player has at the end.
    pub shields_used: [i32; 2],
    pub shields_left: [i32; 2],
    /// The Pokemon that entered after the lead on each side (switches and faint picks).
    pub switches: [i32; 2],
    /// The team indexes of the Pokemon of each side that fainted, in faint order (the order of the 500 ms steps;
    /// team order in one step).
    pub faints: [Vec<usize>; 2],
    /// The turn counter at the end; the battle time (ms); the virtual clock at the end (ms, with the countdown
    /// and the charged move animations).
    pub turns: i32,
    pub duration: i32,
    pub time: i32,
    /// The draws of the random source.
    pub draws: u32,
}

/// One call of an AI, as an observer sees it after the call returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Evaluate {
        side: usize,
    },
    Action {
        side: usize,
        turn: i32,
        result: Option<ActionKind>,
    },
    Switch {
        side: usize,
        team_index: usize,
    },
    Shield {
        side: usize,
        attacker: usize,
        defender: usize,
        result: bool,
    },
}

/// Sees an AI battle: each AI call after it returns, with the draws that it made, and the battle after the start
/// (time 0) and after each 500 ms of virtual time. The calls go through a type
/// parameter, so `NoAiObserver` costs nothing.
pub trait AiObserver {
    /// Whether the observer takes the AI calls.
    const CALLS: bool = false;
    fn call(&mut self, _c: Call, _draws: u32, _b: &Battle, _pk: &[Pokemon], _ais: &[Ai; 2]) {}
    fn step(&mut self, _b: &Battle, _pk: &[Pokemon], _ais: &[Ai; 2]) {}
}

/// The observer of an AI battle that nothing watches.
pub struct NoAiObserver;

impl AiObserver for NoAiObserver {}

/// The AIs of both sides: the `PlayerAi` of the real-time battle.
struct Ais<'a, 'o, O> {
    ai: [Ai<'a>; 2],
    obs: &'o mut O,
}

fn draws(b: &Battle) -> u32 {
    b.rng.map_or(0, |r| r.draws())
}

impl<'gm, O: AiObserver> PlayerAi<'gm> for Ais<'_, '_, O> {
    type Error = Error;

    fn evaluate_matchup(
        &mut self,
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon<'gm>],
        side: usize,
    ) -> Result<(), Error> {
        let b = &mut b.battle;
        let before = draws(b);
        self.ai[side].evaluate_matchup(b, pk)?;
        if O::CALLS {
            let c = Call::Evaluate { side };
            self.obs.call(c, draws(b) - before, b, pk, &self.ai);
        }
        Ok(())
    }

    fn decide_action(
        &mut self,
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon<'gm>],
        side: usize,
        turn: i32,
    ) -> Result<Option<ActionKind>, Error> {
        let b = &mut b.battle;
        let before = draws(b);
        let result = self.ai[side].decide_action(b, pk, turn)?;
        if O::CALLS {
            let c = Call::Action { side, turn, result };
            self.obs.call(c, draws(b) - before, b, pk, &self.ai);
        }
        Ok(result)
    }

    fn decide_switch(
        &mut self,
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon<'gm>],
        side: usize,
    ) -> Result<usize, Error> {
        let b = &mut b.battle;
        let before = draws(b);
        let team_index = self.ai[side].decide_switch(b, pk)?;
        if O::CALLS {
            let c = Call::Switch { side, team_index };
            self.obs.call(c, draws(b) - before, b, pk, &self.ai);
        }
        Ok(team_index)
    }

    fn decide_shield(
        &mut self,
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon<'gm>],
        side: usize,
        attacker: usize,
        defender: usize,
    ) -> Result<bool, Error> {
        let b = &mut b.battle;
        let before = draws(b);
        let result = self.ai[side].decide_shield(b, pk, attacker, defender)?;
        if O::CALLS {
            let c = Call::Shield {
                side,
                attacker,
                defender,
                result,
            };
            self.obs.call(c, draws(b) - before, b, pk, &self.ai);
        }
        Ok(result)
    }

    fn wait_clock(&self, side: usize) -> bool {
        self.ai[side].has(super::Strategy::WaitClock)
    }
}

/// `RunAIBattle`: one AI-vs-AI battle on b to the end. b and the Pokemon of the teams must be new: a battle
/// leaves state on both (the AI flags, the actions, the timers), so a worker builds them again for each battle.
/// The setup: the CMP priorities, the players with an AI of the level of each side, real time at turn 1, a full
/// reset of each team Pokemon, the teams, both leads (each AI evaluates its matchup), then the start.
/// The virtual clock then runs in 500 ms steps until the battle ends, or `Error::TimeCap` after the cap.
pub fn run_ai_battle(
    b: &mut RealTimeBattle,
    pk: &mut [Pokemon],
    archetypes: &[Archetype],
    spec: &AiBattle,
) -> Result<AiBattleResult, Error> {
    run_ai_battle_observed(b, pk, archetypes, spec, &mut NoAiObserver)
}

/// `run_ai_battle` with an observer.
pub fn run_ai_battle_observed<O: AiObserver>(
    b: &mut RealTimeBattle,
    pk: &mut [Pokemon],
    archetypes: &[Archetype],
    spec: &AiBattle,
    obs: &mut O,
) -> Result<AiBattleResult, Error> {
    let mut run = AiBattleRun::start(b, pk, archetypes, spec, obs)?;
    while run.step(b, pk)? {}
    Ok(run.result(b, pk))
}

/// An AI battle that runs step by step: `start` is the setup of `run_ai_battle`, `step` one 500 ms step of the
/// virtual clock. The caller gives the battle and the Pokemon of the start to each call.
pub struct AiBattleRun<'a, 'o, O> {
    ais: Ais<'a, 'o, O>,
    teams: [Vec<usize>; 2],
    max_time: i32,
    /// The time of the next step (ms).
    now: i32,
    /// The slots after the last step: a Pokemon enters only in a step, so a slot changes at most once per step.
    slots: [usize; 2],
    fainted: [Vec<bool>; 2],
    switches: [i32; 2],
    faints: [Vec<usize>; 2],
}

impl<'a, 'o, O: AiObserver> AiBattleRun<'a, 'o, O> {
    /// The setup of the battle and its start; the observer sees the battle at time 0.
    pub fn start(
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon],
        archetypes: &'a [Archetype],
        spec: &AiBattle,
        obs: &'o mut O,
    ) -> Result<Self, Error> {
        if spec.priority > 1 {
            return Err(Error::BadAiBattle(format!("priority {}", spec.priority)));
        }
        if !b.is_new() {
            return Err(Error::BadAiBattle("the battle is not new".to_string()));
        }
        for (side, team) in spec.teams.iter().enumerate() {
            if team.is_empty() {
                return Err(Error::BadAiBattle(format!("side {side} has no Pokemon")));
            }
            if team.iter().any(|&i| i >= pk.len() || pk[i].index != side) {
                return Err(Error::BadAiBattle(format!(
                    "a Pokemon of side {side} is not of that side"
                )));
            }
        }

        let mut ais = Ais {
            ai: [
                Ai::new(0, spec.levels[0], archetypes)?,
                Ai::new(1, spec.levels[1], archetypes)?,
            ],
            obs,
        };
        let players = [0, 1].map(|side| Player {
            priority: i32::from(side == spec.priority),
            ..Player::new(side)
        });
        b.set_up(players, pk.len(), Mulberry32::new(spec.seed))?;
        for (side, team) in spec.teams.iter().enumerate() {
            for &i in team {
                // A Pokemon on the bench has 2 shields in the scenarios (`setRoster` of Player.js).
                pk[i].set_shields(PLAYER_SHIELDS);
                let arena = b.battle.arena(pk, i);
                pk[i].full_reset(&arena).map_err(battle::Error::from)?;
            }
            b.set_team(pk, side, team.clone());
        }
        // The leads evaluate the matchup in set_new_pokemon, before start resets the team.
        for (side, team) in spec.teams.iter().enumerate() {
            b.set_new_pokemon(pk, team[0], side, &mut ais)?;
        }
        b.start(pk, &mut ais)?;
        ais.obs.step(&b.battle, pk, &ais.ai);
        Ok(AiBattleRun {
            ais,
            fainted: spec.teams.clone().map(|t| vec![false; t.len()]),
            teams: spec.teams.clone(),
            max_time: spec.max_time,
            now: 500,
            slots: [b.battle.slot(0), b.battle.slot(1)],
            switches: [0; 2],
            faints: [Vec::new(), Vec::new()],
        })
    }

    /// One 500 ms step of the virtual clock, with the switches and faints of the step; false when the battle has
    /// ended (no timer is left), `Error::TimeCap` past the time cap.
    pub fn step(&mut self, b: &mut RealTimeBattle, pk: &mut [Pokemon]) -> Result<bool, Error> {
        if !b.pending() {
            return Ok(false);
        }
        if self.now > self.max_time {
            return Err(Error::TimeCap);
        }
        b.run_until(pk, self.now, &mut self.ais)?;
        for (k, s) in self.slots.iter_mut().enumerate() {
            if b.battle.slot(k) != *s {
                self.switches[k] += 1;
                *s = b.battle.slot(k);
            }
        }
        for side in 0..2 {
            for (n, &i) in self.teams[side].iter().enumerate() {
                if pk[i].hp <= 0 && !self.fainted[side][n] {
                    self.fainted[side][n] = true;
                    self.faints[side].push(n);
                }
            }
        }
        self.ais.obs.step(&b.battle, pk, &self.ais.ai);
        self.now += 500;
        Ok(true)
    }

    /// The AIs of both sides.
    pub fn ais(&mut self) -> &mut [Ai<'a>; 2] {
        &mut self.ais.ai
    }

    /// The end state of the battle.
    pub fn result(&self, b: &RealTimeBattle, pk: &[Pokemon]) -> AiBattleResult {
        let team = |s: usize| b.battle.players()[s].team.iter().map(|&i| &pk[i]);
        let remaining = [0, 1].map(|s| b.battle.players()[s].remaining_pokemon(pk));
        AiBattleResult {
            winner: (0..2).find(|&s| remaining[s] > 0),
            result: b.result(),
            remaining,
            hp: [0, 1].map(|s| team(s).map(|p| p.hp).collect()),
            max_hp: [0, 1].map(|s| team(s).map(|p| p.stats.hp).collect()),
            shields_used: [0, 1].map(|s| team(s).map(|p| p.shields_used).sum()),
            shields_left: [0, 1].map(|s| b.battle.players()[s].shields),
            switches: self.switches,
            faints: self.faints.clone(),
            turns: b.battle.turns(),
            duration: b.battle.duration(),
            time: b.now(),
            draws: draws(&b.battle),
        }
    }
}
