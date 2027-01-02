//! Simulate a matchup with the battle logic of PvPoke Battle.js and ActionLogic.js.
//!
//! The caller owns the Pokemon (the ranker's list). A `Battle` keeps, for each slot, the index of a Pokemon in
//! that list, and each call takes the list: `set_new_pokemon(list, i, 0)`, `set_new_pokemon(list, j, 1)`, the
//! scenario's shields and start energy on `list[i]` and `list[j]`, then `simulate(list)`. Both slots can hold
//! the same index: a mirror cell, where the two sides are one Pokemon.
//!
//! The Pokemon keep their state after a battle (HP, energy, shields, stat stages, form, the move values), and
//! the next `set_new_pokemon` resets a Pokemon against the opponent of its previous slot. A `Battle`
//! is reused for many battles: its action pool, queues and search buffers keep their capacity, so a battle
//! does not allocate.
//!
//! The timeline (`timeline.rs`) goes to an observer whose `EVENTS` is true (the team ranker's matrix with a
//! timeline); the battle builds no event otherwise.
//!
//! A `RealTimeBattle` (`realtime.rs`, `realtime_step.rs`) is a `Battle` with players on a virtual clock, with the AI
//! of each side behind the `PlayerAi` trait. It has no human players and no timeline.

mod action;
mod dp;
mod dp_queue;
mod logic;
mod margin;
mod plan;
mod player;
mod players;
mod policy;
mod random;
mod realtime;
mod realtime_step;
mod shield;
mod simulated;
mod step;
mod timeline;
mod timing;
mod usemove;
mod wouldshield;

#[cfg(test)]
mod tests;

use std::fmt;

pub use action::{Action, ActionKind, ChargedMove, Gulp};
pub(crate) use logic::decide_action;
pub(crate) use player::PLAYER_SHIELDS;
pub use player::Player;
pub use players::{Venue, Venues};
pub use policy::{DecisionMethod, Override, Policy, ShieldPolicy};
pub use random::{Mulberry32, Weighted, choose_option};
pub use realtime::{BattleResult, Phase, PlayerAi, RealTimeBattle};
pub(crate) use simulated::{set_pair, simulate_cached};
pub use timeline::{BuffKind, EventKind, Timeline, TimelineEvent, Value};

use crate::pokemon::{self, Arena, DamageTable, MoveId, Pokemon};

/// One turn (ms).
const TURN_MS: i32 = 500;
const CHARGED_MINIGAME_TIME: i32 = 10000;
const INSTANT_MOVE_TIME: i32 = 3000;
/// A battle ends after this time (ms).
const TIME_CAP: i32 = 240000;
/// The league and level cap of a new battle, also the arena of the AI's scenario battles.
const NEW_CP: i32 = 1500;
const NEW_LEVEL_CAP: f64 = 50.0;
const ENERGY_CAP: i32 = 100;
const AEGISLASH_SHIELD_GAIN: i32 = 6;
const GULP_GULPING_HP_RATIO: f64 = 0.5;
/// The display times of the timeline (ms): the shield offset, the display of an instant move, the switch marker.
const SHIELD_DISPLAY_OFFSET: i32 = 8500;
const INSTANT_DISPLAY_TIME: i32 = 2000;
const SWITCH_MARKER_TIME: i32 = 45000;
/// The priority that a switch loses on the turn after a charged move.
const SWITCH_AFTER_CHARGED_PRIORITY: i32 = 40;

/// The form ids and the species id that the battle rules name.
const AEGISLASH_SHIELD: &str = "aegislash_shield";
const CRAMORANT: &str = "cramorant";
const CRAMORANT_GULPING: &str = "cramorant_gulping";
const CRAMORANT_GORGING: &str = "cramorant_gorging";

/// An error of a battle. The battle state is partial after one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A battle starts with an empty slot.
    NoPokemon,
    /// A charged action refers to a move the Pokemon does not have.
    NoMove,
    /// A Pokemon call failed (the move checks of `set_new_pokemon`, a reset, a form change).
    Pokemon(pokemon::Error),
    /// The battle already has players.
    Players(&'static str),
    /// A real-time call on a battle that is not set up for it.
    RealTime(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoPokemon => write!(f, "battle: both pokemon slots must be set"),
            Error::NoMove => write!(f, "battle: charged action refers to a missing move"),
            Error::Pokemon(e) => write!(f, "battle: {e}"),
            Error::Players(why) => write!(f, "battle: players: {why}"),
            Error::RealTime(why) => write!(f, "battle: real time: {why}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<pokemon::Error> for Error {
    fn from(e: pokemon::Error) -> Self {
        Error::Pokemon(e)
    }
}

/// The HP and energy of a Pokemon when the battle starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartingValues {
    pub hp: i32,
    pub energy: i32,
}

/// The winner of a battle: the slot of the Pokemon with the higher battle rating, `None` for a tie (the other
/// fields are then zero except `rating`). `shields` is the shield count of the Pokemon in slot 0, whichever
/// Pokemon won (PvPoke's winner block).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Winner {
    pub slot: Option<usize>,
    pub rating: i32,
    pub hp: i32,
    pub energy: i32,
    pub buffs: [i32; 2],
    pub shields: i32,
}

/// Receives the state of a battle after its start and after each step, and each action before it resolves (the
/// step trace of the port check and of tests). The battle calls it through a type parameter, so `NoObserver`
/// costs nothing.
pub trait Observer {
    /// Whether the observer takes the timeline events: the battle builds them only then.
    const EVENTS: bool = false;
    /// Whether it also takes the display-only tap events (`EventKind::is_tap`).
    const TAPS: bool = Self::EVENTS;
    /// One timeline event (only when `EVENTS` is true).
    fn event(&mut self, _e: TimelineEvent) {}
    /// After the start: the Pokemon of slots 0 and 1.
    fn start(&mut self, _slot0: &Pokemon, _slot1: &Pokemon) {}
    /// An action of the step, before it resolves (`valid` is its value then).
    fn action(&mut self, _a: &Action) {}
    /// After a step: the turn it processed, the battle time after it (ms), the Pokemon of slots 0 and 1.
    fn step(&mut self, _turn: i32, _time: i32, _slot0: &Pokemon, _slot1: &Pokemon) {}
}

/// The observer of a battle that nothing watches.
pub struct NoObserver;

impl Observer for NoObserver {}

/// A battle between the Pokemon of its two slots, reused for many battles. It is owned by one worker.
#[derive(Clone, Debug)]
pub struct Battle {
    /// The league CP limit.
    pub cp: i32,
    pub level_cap: f64,
    /// The list index of the Pokemon in each slot.
    slots: [Option<usize>; 2],
    /// The slots of the battle that runs (set by `start`).
    cell: [usize; 2],
    table: DamageTable,

    // The turn state, reset by start. Times are in ms.
    time: i32,
    turns: i32,
    last_processed_turn: i32,
    action_index: usize,
    /// The actions of the battle; the queues hold indexes into it.
    actions: Vec<Action>,
    queued: Vec<usize>,
    turn_actions: Vec<usize>,
    charged_last_turn: bool,
    use_priority: bool,
    round_charged_move_used: i32,
    round_shield_used: bool,
    /// An "hp" form change of this turn (its animation pauses both Pokemon).
    round_form_animation: bool,
    turns_to_win: [i32; 2],
    starting_values: [StartingValues; 2],
    /// The display time of the timeline (ms) and whether the switch marker was shown.
    display_time: i32,
    switch_marked: bool,

    // The results of simulate.
    duration: i32,
    battle_ratings: [i32; 2],
    winner: Winner,

    // The buffers of the battle logic.
    survival: Vec<logic::SurvivalState>,
    dp: dp::Search,

    /// The random source of the buff rolls and of the AI (`None`: every draw is 0).
    pub rng: Option<Mulberry32>,
    /// Decision method of a simulated battle (`Default` or `Random`).
    pub decision_method: DecisionMethod,
    /// The choices that replace decisions of a simulated battle.
    pub policy: Option<Policy>,
    /// The mode of a `RealTimeBattle`: the AI decides the shields, and chance buffs are random.
    real_time: bool,
    players: Vec<Player>,

    /// The battle that each list Pokemon is attached to.
    pub venues: Venues,
}

impl Default for Battle {
    fn default() -> Self {
        Battle::new()
    }
}

/// `ScenarioEnergy`: the start energy of the ranked Pokemon p and its opponent o in a scenario: the energy of
/// `energy[0] * 500 / p's fast move cooldown` fast moves (at least one, at most 100 energy), each side with its
/// own fast move, or 0 for a side whose scenario energy is 0. The opponent's count uses p's fast move.
pub fn scenario_energy(p: &Pokemon, o: &Pokemon, energy: [i32; 2]) -> (i32, i32) {
    let count = (energy[0] * TURN_MS / p.mv(fast_of(p)).cooldown()).max(1);
    let side = |x: &Pokemon, e: i32| {
        if e == 0 {
            0
        } else {
            (x.mv(fast_of(x)).energy_gain() * count).min(ENERGY_CAP)
        }
    };
    (side(p, energy[0]), side(o, energy[1]))
}

impl Battle {
    /// `New`: a battle at CP 1500 and level cap 50, with no Pokemon.
    pub fn new() -> Battle {
        Battle {
            cp: NEW_CP,
            level_cap: NEW_LEVEL_CAP,
            slots: [None; 2],
            cell: [0, 0],
            table: DamageTable::default(),

            time: 0,
            turns: 0,
            last_processed_turn: 0,
            action_index: 0,
            // A battle has at most about two actions for each of its 481 turns.
            actions: Vec::with_capacity(1024),
            queued: Vec::with_capacity(16),
            turn_actions: Vec::with_capacity(16),
            charged_last_turn: false,
            use_priority: false,
            round_charged_move_used: 0,
            round_shield_used: false,
            round_form_animation: false,
            turns_to_win: [0; 2],
            starting_values: [StartingValues::default(); 2],
            display_time: 0,
            switch_marked: false,
            duration: 0,
            battle_ratings: [0; 2],
            winner: Winner::default(),
            survival: Vec::with_capacity(64),
            dp: dp::Search::default(),
            rng: None,
            decision_method: DecisionMethod::Default,
            policy: None,
            real_time: false,

            players: Vec::new(),

            venues: Venues::default(),
        }
    }

    /// The arena that list Pokemon i reads now: the league, and as the
    /// opponent the Pokemon in the other slot of the slot named by its index; before `set_new_pokemon` gives it
    /// its new index, that is the opponent of its previous slot. Itself for a mirror cell. The ranker gives it to
    /// `generate_move_usage` after a battle. A Pokemon attached to a scenario
    /// battle of the AI reads the arena of that battle (`Venue`).
    pub fn arena(&self, pk: &[Pokemon], i: usize) -> Arena {
        let league = league_of(self, i);
        match arena_opponent(self, pk, i) {
            None => league,
            Some(o) if o == i => league.against_itself(),
            Some(o) => league.against(pk[o].defender()),
        }
    }

    /// `DamageTo`: the damage of move m of list Pokemon a against list Pokemon d, from the damage table. The
    /// league is the one of a's arena (an Aegislash charged move reads its CP).
    #[inline(always)]
    pub(crate) fn damage(&mut self, pk: &[Pokemon], a: usize, d: usize, m: MoveId) -> i32 {
        let (index, attacker, defender) = (pk[a].index, &pk[a], &pk[d]);
        if let Some(damage) = self.table.damage_fast(index, attacker, defender, m) {
            return damage;
        }
        let league = league_of(self, a);
        self.table
            .damage_slow(index, attacker, defender, m, &league)
    }

    /// `SetCP`: the CP limit; the Pokemon in the slots are initialized for it.
    pub fn set_cp(&mut self, pk: &mut [Pokemon], cp: i32) -> Result<(), Error> {
        self.cp = cp;
        initialize_slots(self, pk)
    }

    /// `SetLevelCap`: the level cap; the Pokemon in the slots are initialized again. A cup with a level cap
    /// sets it.
    pub fn set_level_cap(&mut self, pk: &mut [Pokemon], level_cap: f64) -> Result<(), Error> {
        self.level_cap = level_cap;
        initialize_slots(self, pk)
    }

    /// Empties both slots (for a new list).
    pub fn clear_pokemon(&mut self) {
        self.slots = [None; 2];
        self.table.clear();
    }

    /// The list index of the Pokemon in each slot.
    pub fn slots(&self) -> [Option<usize>; 2] {
        self.slots
    }

    /// `SetNewPokemon` (simulated battle, no initialize): list Pokemon i goes into `slot`. It takes the battle's
    /// level cap, its moves are checked, and it is reset for a battle before it gets its index and slot (so the
    /// reset computes the move damage against the opponent of its previous slot). The errors are the ones of
    /// `check_moves` and `reset_for_battle`.
    pub fn set_new_pokemon(
        &mut self,
        pk: &mut [Pokemon],
        i: usize,
        slot: usize,
    ) -> Result<(), Error> {
        pk[i].set_level_cap(self.level_cap);
        pokemon::check_moves(&pk[i])?;
        let arena = self.arena(pk, i);
        pk[i].reset_for_battle(&arena)?;
        pk[i].index = slot;
        self.slots[slot] = Some(i);
        self.table.clear();
        Ok(())
    }

    /// `Simulate` (no timeline): start, then steps until a Pokemon faints or the time passes 240000 ms, then the
    /// battle ratings and the winner.
    pub fn simulate(&mut self, pk: &mut [Pokemon]) -> Result<(), Error> {
        self.simulate_observed(pk, &mut NoObserver)
    }

    /// `simulate` with an observer of each step.
    pub fn simulate_observed<O: Observer>(
        &mut self,
        pk: &mut [Pokemon],
        obs: &mut O,
    ) -> Result<(), Error> {
        simulated::run(self, pk, [false; 2], obs)
    }

    /// The turn number: 1 after the start, the next turn after a battle.
    pub fn turns(&self) -> i32 {
        self.turns
    }

    /// The battle time at the end of the last step (ms).
    pub fn duration(&self) -> i32 {
        self.duration
    }

    /// For each slot, the turn after which that Pokemon fainted (0 when it did not).
    pub fn turns_to_win(&self) -> [i32; 2] {
        self.turns_to_win
    }

    /// The battle ratings of the last battle.
    pub fn battle_ratings(&self) -> [i32; 2] {
        self.battle_ratings
    }

    /// The winner of the last battle.
    pub fn winner(&self) -> Winner {
        self.winner
    }

    /// The HP and energy of both Pokemon at the start of the last battle.
    pub fn starting_values(&self) -> [StartingValues; 2] {
        self.starting_values
    }

    /// Whether charged move priority applies in the last battle.
    pub fn use_priority(&self) -> bool {
        self.use_priority
    }
}

/// The arena of list Pokemon i without the opponent: the league of the battle, or CP 1500 and level cap 50 for a
/// Pokemon attached to a scenario battle of the AI.
#[inline(always)]
pub(crate) fn league_of(b: &Battle, i: usize) -> Arena {
    match b.venues.get(i) {
        Venue::Scenario(_) => Arena::new(NEW_CP, NEW_LEVEL_CAP),
        Venue::Live => Arena::new(b.cp, b.level_cap),
    }
}

/// The list index of the opponent in the arena of list Pokemon i. It can be another Pokemon than the one in the other
/// slot of b, because a scenario battle of the AI has its own slots.
fn arena_opponent(b: &Battle, pk: &[Pokemon], i: usize) -> Option<usize> {
    let slots = b.venues.scenario_slots(i).unwrap_or(b.slots);
    slots[if pk[i].index == 0 { 1 } else { 0 }]
}

fn initialize_slots(b: &mut Battle, pk: &mut [Pokemon]) -> Result<(), Error> {
    for i in b.slots.into_iter().flatten() {
        let arena = b.arena(pk, i);
        pk[i].initialize_at_cp(&arena)?;
    }
    b.table.clear();
    Ok(())
}

/// The alternative form of a form change ("" when the data has none, which `change_form` refuses).
fn alternative_form(fc: &crate::gamemaster::FormChange) -> &str {
    fc.alternative_form_id.as_deref().unwrap_or("")
}

/// The move of a charged action of p: the move of the slot, or the Gulp Missile of the extra pool.
fn charged_move_of(p: &Pokemon, c: ChargedMove) -> Option<MoveId> {
    match c {
        ChargedMove::Slot(i) => p.charged_moves.get(i),
        ChargedMove::Gulp(g) => p.find_in(&p.extra_charged_move_pool, g.move_id()),
    }
}

/// The selected fast move of p.
fn fast_of(p: &Pokemon) -> MoveId {
    p.fast_move.expect("a Pokemon in a battle has a fast move")
}
