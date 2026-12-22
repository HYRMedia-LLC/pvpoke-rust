//! Rank a team against a list of candidates.

mod matrix;

mod rank;
mod traits;

#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::fmt;

pub use matrix::{MatrixPoints, damage_by_stats};
pub use rank::{
    Candidate, Context, League, Matchup, MatrixDirection, Moveset, RankResult, Ranker, ShieldMode,
};
pub use traits::{Similarity, Traits, generate_traits, moveset_string};

use crate::gamemaster::{Cup, GameMaster, RankingEntry};
use crate::pokemon::{self, Arena, Pokemon};
use crate::{battle, roster};

/// An error of the team ranker.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// A rank call with an empty team.
    EmptyTeam,
    /// A Pokemon without max HP has no battle rating (the species of both sides).
    NoMaxHp(String, String),
    NoFastMove,
    /// A required charged move slot is empty.
    NilChargedMove,
    /// The move type is not one of the 18 types (the move id).
    MoveType(String),
    /// A cup name that is not in the gamemaster.
    UnknownCup(String),
    Battle(battle::Error),
    Pokemon(pokemon::Error),
    Roster(roster::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::EmptyTeam => write!(f, "teamranker: rank with an empty team"),
            Error::NoMaxHp(p, o) => write!(
                f,
                "teamranker: a Pokemon without max HP has no battle rating: {p} vs {o}"
            ),
            Error::NoFastMove => write!(f, "teamranker: Pokemon without a fast move"),
            Error::NilChargedMove => write!(f, "teamranker: a required charged move slot is empty"),
            Error::MoveType(id) => {
                write!(f, "teamranker: move type is not one of the 18 types: {id}")
            }
            Error::UnknownCup(c) => write!(f, "teamranker: unknown cup: {c:?}"),
            Error::Battle(e) => write!(f, "teamranker: {e}"),
            Error::Pokemon(e) => write!(f, "teamranker: {e}"),
            Error::Roster(e) => write!(f, "teamranker: {e}"),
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

impl From<roster::Error> for Error {
    fn from(e: roster::Error) -> Self {
        Error::Roster(e)
    }
}

// The score constants of `rank`.
/// A battle rating is (health share + damage share) * 500.
const RATING_SCALE: f64 = 500.0;
/// A matchup above this rating is a win.
const SCORE_MID: f64 = 500.0;
/// The meta weighting target.
const SCORE_MAX: f64 = 1000.0;
const ALT_SCORE_EXP: f64 = 0.85;
const SCORE_EXP: f64 = 0.75;
/// The share of the distance to 1000 that a meta Pokemon gains.
const META_FACTOR: f64 = 0.85;
/// A "column" matrix shows 1000 - rating.
const RATING_DIRECTION: i32 = 1000;
/// One turn in milliseconds.
const TURN_MS: i64 = 500;
/// The maximum start energy.
const START_ENERGY_CAP: i64 = 100;
/// The cup name of a custom cup.
const CUSTOM_CUP: &str = "custom";
/// The level cap of a cup without one.
pub const DEFAULT_LEVEL_CAP: f64 = 50.0;

/// `AverageShieldRating`: the 0-0 and 1-1 shield ratings of the "average" shield mode combined as the 1:3
/// weighted geometric mean round((r0 * r1^3)^(1/4)).
pub fn average_shield_rating(r0: i32, r1: i32) -> i32 {
    let (r0, r1) = (f64::from(r0), f64::from(r1));
    libm::pow(r0 * libm::pow(r1, 3.0), 0.25).round() as i32
}

/// `MatchupScores`: the score curve of one matchup, (score, alternative score). Above 500 the score is
/// 500 + d^0.75 and the alternative score 500 + d^0.85 (d = rating - 500); otherwise both are rating / 2. The
/// curve is not continuous: a rating of 500 gives 250 and 501 gives 501.
pub fn matchup_scores(rating: f64) -> (f64, f64) {
    if rating > SCORE_MID {
        let d = rating - SCORE_MID;
        (
            SCORE_MID + libm::pow(d, SCORE_EXP),
            SCORE_MID + libm::pow(d, ALT_SCORE_EXP),
        )
    } else {
        (rating / 2.0, rating / 2.0)
    }
}

/// `MetaWeight`: a score above 500 weighted by meta relevance: a meta Pokemon moves 85% of the way to 1000, any
/// other Pokemon loses 15% of its distance above 500 (1 - 0.85 in f64, 0.15000000000000002, as PvPoke).
pub fn meta_weight(score: f64, alternative_score: f64, is_meta: bool) -> (f64, f64) {
    let factor = META_FACTOR;
    if is_meta {
        (
            score + (SCORE_MAX - score) * factor,
            alternative_score + (SCORE_MAX - alternative_score) * factor,
        )
    } else {
        (
            score - (score - SCORE_MID) * (1.0 - factor),
            alternative_score - (alternative_score - SCORE_MID) * (1.0 - factor),
        )
    }
}

/// The battle rating of a Pokemon: floor((its HP share + the opponent's lost HP share) * 500). Both max HP
/// values are positive.
fn match_rating(self_hp: i32, self_max: i32, opp_hp: i32, opp_max: i32) -> i32 {
    let health = f64::from(self_hp) / f64::from(self_max);
    let damage = f64::from(opp_max - opp_hp) / f64::from(opp_max);
    ((health + damage) * RATING_SCALE).floor() as i32
}

/// The order of two floats that are never NaN.
fn cmp_f64(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// The multi-battle settings of one side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub shields: i32,
    /// 0 never, 1 selective, 2 always bait.
    pub bait: i32,
    /// The fraction of the max HP, 0 to 1.
    pub start_hp: f64,
    /// The number of 500 ms turns of fast moves, 0 or more.
    pub start_energy: i32,
    /// Milliseconds.
    pub start_cooldown: i32,
    pub optimize_move_timing: bool,
    /// Attack and defense stages.
    pub start_stat_buffs: [i32; 2],
}

impl Default for Settings {
    /// `DefaultSettings`.
    fn default() -> Self {
        Settings {
            shields: 1,
            bait: 1,
            start_hp: 1.0,
            start_energy: 0,
            start_cooldown: 0,
            optimize_move_timing: true,
            start_stat_buffs: [0, 0],
        }
    }
}

/// `ApplySettingsToPokemon`: the start values of s on p without a reset; they take effect at the next reset.
/// The start energy is the energy of the whole fast moves that fit in `s.start_energy` turns, at most 100. A
/// bait, start cooldown, timing flag or start buff other than the default marks p custom (never cleared). A
/// Pokemon without a fast move is `Error::NoFastMove` with nothing changed.
pub fn apply_settings_to_pokemon(s: &Settings, p: &mut Pokemon) -> Result<(), Error> {
    let fast = p.mv(p.fast_move.ok_or(Error::NoFastMove)?);
    let count = i64::from(s.start_energy) * TURN_MS / i64::from(fast.cooldown());
    let start_energy = (i64::from(fast.energy_gain()) * count).min(START_ENERGY_CAP) as i32;
    let def = Settings::default();

    p.bait_shields = s.bait;
    p.start_hp = (s.start_hp * f64::from(p.stats.hp)).floor() as i32;
    p.start_energy = start_energy;
    p.start_cooldown = s.start_cooldown;
    p.optimize_move_timing = s.optimize_move_timing;
    p.start_stat_buffs = s.start_stat_buffs;
    if s.bait != def.bait
        || s.start_cooldown != def.start_cooldown
        || s.optimize_move_timing != def.optimize_move_timing
        || s.start_stat_buffs != def.start_stat_buffs
    {
        p.is_custom = true;
    }
    Ok(())
}

/// The format of a Team Builder run or a page: the CP
/// limit, the level cap, the cup and its overall ranking file.
#[derive(Clone, Copy, Debug)]
pub struct Format<'a> {
    pub cp: i32,
    pub level_cap: f64,
    pub cup: &'a Cup,
    pub rankings: Option<&'a [RankingEntry]>,
}

impl<'a> Format<'a> {
    /// The gamemaster cup of a name at a CP: the level cap of the cup, else `level_cap`.
    pub fn new(
        gm: &'a GameMaster,
        cup_name: &str,
        cp: i32,
        level_cap: f64,
        rankings: Option<&'a [RankingEntry]>,
    ) -> Result<Format<'a>, Error> {
        let cup = gm
            .cup_by_name(cup_name)
            .ok_or_else(|| Error::UnknownCup(cup_name.to_string()))?;
        Ok(Format {
            cp,
            level_cap: cup_level_cap(cup).unwrap_or(level_cap),
            cup,
            rankings,
        })
    }

    /// The arena of the format, without an opponent.
    pub fn arena(&self) -> Arena {
        Arena::new(self.cp, self.level_cap)
    }
}

/// The level cap of a cup, when it has one.
fn cup_level_cap(c: &Cup) -> Option<f64> {
    c.level_cap.filter(|&l| l != 0.0)
}
