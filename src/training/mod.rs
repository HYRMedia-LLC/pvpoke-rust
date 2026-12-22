//! PvPoke Training AI decisions and scenario battles.

mod ai;
mod aibattle;
mod decide;
mod scenario;

#[cfg(test)]
mod tests;

use std::fmt;

use serde::Deserialize;

use crate::{battle, pokemon};
pub use ai::{Ai, calculate_potential_damage};
pub use aibattle::{
    AiBattle, AiBattleResult, AiBattleRun, AiObserver, Call, DEFAULT_MAX_TIME, NoAiObserver,
    run_ai_battle, run_ai_battle_observed,
};
pub use decide::{MoveGuess, SwitchPower, protect_switch_options, switch_weight};
pub use scenario::{Scenario, ScenarioKind, Scenarios};

/// An error of the Training AI.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The archetype file has no level.
    NoArchetypes,
    /// The archetype file does not decode (the decoder's message).
    Archetypes(String),
    /// A level without an archetype.
    UnknownLevel(usize),
    /// A charged move slot that the AI reads is empty.
    MissingMove,
    /// `decide_action` before the first `evaluate_matchup`.
    NoStrategy,
    /// A pick without options: `decide_switch` without a living bench Pokemon, or `decide_shield` against an
    /// attacker without charged moves.
    NoOptions,
    /// A Pokemon of a scenario has more than 2 shields.
    Shields,
    /// The AI battle is not valid (an empty team, a Pokemon of the other side, a bad priority, a battle that is
    /// not new).
    BadAiBattle(String),
    /// The AI battle did not end before its time cap.
    TimeCap,
    Battle(battle::Error),
    Pokemon(pokemon::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoArchetypes => write!(f, "training: no AI archetypes"),
            Error::Archetypes(e) => write!(f, "training: aiArchetypes.json: {e}"),
            Error::UnknownLevel(l) => write!(f, "training: no AI archetype for the level {l}"),
            Error::MissingMove => write!(f, "training: the AI reads a move that does not exist"),
            Error::NoStrategy => {
                write!(f, "training: decideAction before the first evaluateMatchup")
            }
            Error::NoOptions => write!(f, "training: the AI has no option to choose from"),
            Error::Shields => write!(f, "training: a Pokemon has more than 2 shields"),
            Error::BadAiBattle(why) => write!(f, "training: invalid AI battle: {why}"),
            Error::TimeCap => {
                write!(f, "training: the AI battle did not end before the time cap")
            }
            Error::Battle(e) => write!(f, "training: {e}"),
            Error::Pokemon(e) => write!(f, "training: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<battle::Error> for Error {
    fn from(e: battle::Error) -> Self {
        Error::Battle(e)
    }
}

impl From<pokemon::Error> for Error {
    fn from(e: pokemon::Error) -> Self {
        Error::Pokemon(e)
    }
}

/// A strategy of an archetype. The names the AI does not read (DEFAULT, SHIELD, SWITCH_ADVANCED,
/// OPTIMIZE_TIMING, SACRIFICIAL_SWAP) are in the file too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    Default,
    Shield,
    SwitchBasic,
    SwitchFarm,
    SwitchAdvanced,
    FarmEnergy,
    Overfarm,
    BaitShields,
    WaitClock,
    OptimizeTiming,
    PreserveSwitchAdvantage,
    AdvancedShielding,
    BadDecisionProtection,
    SacrificialSwap,
}

impl Strategy {
    /// The strategy of a name of the file (case-sensitive); `None` for a name the AI does not know, which no
    /// rule reads.
    pub fn parse(name: &str) -> Option<Strategy> {
        Some(match name {
            "DEFAULT" => Strategy::Default,
            "SHIELD" => Strategy::Shield,
            "SWITCH_BASIC" => Strategy::SwitchBasic,
            "SWITCH_FARM" => Strategy::SwitchFarm,
            "SWITCH_ADVANCED" => Strategy::SwitchAdvanced,
            "FARM_ENERGY" => Strategy::FarmEnergy,
            "OVERFARM" => Strategy::Overfarm,
            "BAIT_SHIELDS" => Strategy::BaitShields,
            "WAIT_CLOCK" => Strategy::WaitClock,
            "OPTIMIZE_TIMING" => Strategy::OptimizeTiming,
            "PRESERVE_SWITCH_ADVANTAGE" => Strategy::PreserveSwitchAdvantage,
            "ADVANCED_SHIELDING" => Strategy::AdvancedShielding,
            "BAD_DECISION_PROTECTION" => Strategy::BadDecisionProtection,
            "SACRIFICIAL_SWAP" => Strategy::SacrificialSwap,
            _ => return None,
        })
    }
}

/// The strategy that an AI plays in a matchup (the option names of `evaluate_matchup`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tactic {
    Default,
    SwitchBasic,
    SwitchFarm,
    BaitShields,
    Farm,
}

impl Tactic {
    /// PvPoke's name ("DEFAULT", "SWITCH_BASIC", ...).
    pub fn as_str(self) -> &'static str {
        match self {
            Tactic::Default => "DEFAULT",
            Tactic::SwitchBasic => "SWITCH_BASIC",
            Tactic::SwitchFarm => "SWITCH_FARM",
            Tactic::BaitShields => "BAIT_SHIELDS",
            Tactic::Farm => "FARM",
        }
    }

    /// Whether the name contains "SWITCH".
    pub fn is_switch(self) -> bool {
        matches!(self, Tactic::SwitchBasic | Tactic::SwitchFarm)
    }
}

/// One entry of aiArchetypes.json: the settings of one difficulty level. Entry i is level i (0 Novice, 1 Rival,
/// 2 Elite, 3 Champion). With given teams only `energy_guess_range`, `reaction_time` and `strategies` change
/// the AI; `charged_move_count` and `iv_combo_range` are for generated rosters, `move_guess_certainty` is not
/// used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archetype {
    pub name: String,
    pub level: i32,
    pub charged_move_count: i32,
    pub energy_guess_range: i32,
    pub move_guess_certainty: i32,
    /// Turns.
    pub reaction_time: i32,
    pub iv_combo_range: i32,
    pub strategies: Vec<Strategy>,
}

impl Archetype {
    /// `HasStrategy`.
    pub fn has(&self, s: Strategy) -> bool {
        self.strategies.contains(&s)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
#[derive(Default)]
struct ArchetypeFile {
    name: String,
    level: i32,
    charged_move_count: i32,
    energy_guess_range: i32,
    move_guess_certainty: i32,
    reaction_time: i32,
    iv_combo_range: i32,
    strategies: Vec<String>,
}

/// `ParseArchetypes`: decodes aiArchetypes.json. An unknown field is an error: a new AI property in the data
/// needs a code change.
pub fn parse_archetypes(b: &[u8]) -> Result<Vec<Archetype>, Error> {
    let file: Vec<ArchetypeFile> =
        serde_json::from_slice(b).map_err(|e| Error::Archetypes(e.to_string()))?;
    if file.is_empty() {
        return Err(Error::NoArchetypes);
    }
    Ok(file
        .into_iter()
        .map(|a| Archetype {
            name: a.name,
            level: a.level,
            charged_move_count: a.charged_move_count,
            energy_guess_range: a.energy_guess_range,
            move_guess_certainty: a.move_guess_certainty,
            reaction_time: a.reaction_time,
            iv_combo_range: a.iv_combo_range,
            strategies: a
                .strategies
                .iter()
                .filter_map(|s| Strategy::parse(s))
                .collect(),
        })
        .collect())
}

/// The share of its maximum HP that a Pokemon has left.
fn hp_ratio(p: &pokemon::Pokemon) -> f64 {
    f64::from(p.hp) / f64::from(p.stats.hp)
}

/// `roundHalfUp`: the nearest integer with halves toward +Inf (-2.5 gives -2), the rounding of the AI weights,
/// which can be negative (`round` takes halves away from zero).
pub fn round_half_up(x: f64) -> f64 {
    let r = x.round();
    if x - r == 0.5 { r + 1.0 } else { r }
}
