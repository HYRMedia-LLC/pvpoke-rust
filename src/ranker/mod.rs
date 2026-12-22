//! Rank the Pokemon in a cup with PvPoke's scenario and overall scoring rules.
//!
//! A battle can change the form, the name and the moves of a Pokemon, and the ranking reads them: the species name
//! when a row starts, and the moves after the last matchup. `plan.rs` finds the battles that give these values, so
//! worker threads (`workers.rs`) play the battles in any order and give the result of a run on one thread.

mod commit;
mod lists;
mod matchups;
mod output;
mod overall;
mod pipeline;
mod plan;
mod rows;
mod score;
mod workers;

#[cfg(test)]
mod tests;

use std::fmt;
use std::num::NonZeroUsize;

pub use output::{MatchupOut, Matrix, MovesOut, Moveset, RankEntry, encode};
pub use overall::{OVERALL_CATEGORIES, OverallEntry, OverallResult, OverallStats, build_overall};
pub use pipeline::{
    Read, auto_config, build_overall_from, custom_auto_config, custom_config, overall_file,
    overall_path, page_scenario, pipeline, ranking_data, sources_config,
};

use crate::battle::{self, Battle};
use crate::gamemaster::{Cup, GameMaster, OverrideSet, RankingEntry, Scenario};
use crate::pokemon::{self, Arena, Pokemon};
use crate::roster;

/// The cup name of a custom cup object (PvPoke's custom rankings page): the scoring runs 7 passes, and the low
/// performers leave the Pokemon list too.
pub const CUSTOM_CUP: &str = "custom";

/// The default level cap of a battle.
const DEFAULT_LEVEL_CAP: f64 = 50.0;

/// How the ranked Pokemon get their moves, the two modes of PvPoke's Ranker.js.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MoveSelectMode {
    /// The moves come from the ranking data (`Config::ranking_data`) and the override sets.
    #[default]
    Force,
    /// The moves come from the move usage: no battle runs, every rating is 500.
    Auto,
}

/// One ranking run of one cup and CP.
#[derive(Clone, Debug)]
pub struct Config {
    pub cp: i32,
    /// A gamemaster cup (found by name) or a custom cup (name `CUSTOM_CUP`).
    pub cup: Cup,
    /// Overrides the cup's excludeLowPokemon (leave the Pokemon with an overall score below 70 out of the
    /// targets); `None` keeps the cup's.
    pub exclude_low: Option<bool>,
    /// `None` = the gamemaster's ranking scenarios.
    pub scenarios: Option<Vec<Scenario>>,
    /// The overall ranking whose move usage selects the movesets in force mode (required there): the first
    /// entry of a species gives its moves. An empty list makes every species use `auto_select_moves`.
    pub ranking_data: Option<Vec<RankingEntry>>,
    /// The overall ranking of the "all" cup at the CP, which marks the low-scoring Pokemon; `None` = none.
    pub all_overall: Option<Vec<RankingEntry>>,
    /// The override sets; for a (league, cup) the last set wins. The set of the run's league and cup locks the
    /// moves of its entries, gives their weights and the editor scores of the overall ranking.
    pub overrides: Vec<OverrideSet>,
    pub move_select_mode: MoveSelectMode,
    /// Build the roster and select moves only for these species. `None` selects the full cup.
    /// An empty list or a list with no eligible Pokemon gives `Error::EmptyRanking`.
    pub species: Option<Vec<String>>,
}

impl Config {
    /// A force-mode run of the cup at cp with no data: the caller sets the ranking data.
    pub fn new(cp: i32, cup: Cup) -> Config {
        Config {
            cp,
            cup,
            exclude_low: None,
            scenarios: None,
            ranking_data: None,
            all_overall: None,
            overrides: Vec::new(),
            move_select_mode: MoveSelectMode::Force,
            species: None,
        }
    }
}

/// Options of a run. They never change the ranking.
#[derive(Clone, Copy, Debug, Default)]
pub struct RunOptions {
    /// Keep the rating matrix of each scenario.
    pub matrix: bool,
    /// The threads that play the battles. 1 runs them on the calling thread, which a target without threads needs.
    /// `None` selects a count from the size of the cup and the CPU count.
    pub workers: Option<NonZeroUsize>,
}

/// The ranking of one scenario.
#[derive(Clone, Debug)]
pub struct ScenarioResult<'gm> {
    pub slug: String,
    pub entries: Vec<RankEntry<'gm>>,
    /// The rating matrix of the matchups (`RunOptions::matrix`).
    pub matrix: Option<Matrix>,
}

/// One entry per ranked scenario, in scenario order.
#[derive(Clone, Debug, Default)]
pub struct RunResult<'gm> {
    pub scenarios: Vec<ScenarioResult<'gm>>,
    /// The real cells that the run played, over every scenario: the battles in force mode (the cells of the
    /// symmetric shortcut play none).
    pub real_cells: usize,
}

/// An error of a ranking run.
#[derive(Debug)]
pub enum Error {
    /// The observer stopped the run.
    Canceled,
    /// A cup name that is not custom and not in the gamemaster.
    UnknownCup(String),
    /// Force mode without ranking data, or a data file that is missing.
    NoRankingData(String),
    /// A scenario ranks no Pokemon.
    EmptyRanking,
    /// A Pokemon without a fast move or a first charged move.
    MissingMove(String),
    /// A Pokemon with an extra charged move pool got a move usage without extra charged moves (Pokemon,
    /// opponent).
    NoExtraUsage(String, String),
    /// A target with no ranked Pokemon at its index (target, rows).
    TargetIndex(usize, usize),
    /// The Pokemon list.
    Roster(roster::Error),
    /// A battle.
    Battle(battle::Error),
    /// A Pokemon call of the ranking (a reset, the move usage), with the species.
    Pokemon(String, pokemon::Error),
    /// The scenario ranking did not give the five scenario rankings of the overall ranking.
    PipelineScenarios,
    /// The five category rankings of the overall ranking differ in length (category, its length, leads).
    OverallLength(&'static str, usize, usize),
    /// An overall entry of a species that the gamemaster does not have.
    OverallSpecies(String),
    /// A moveset move of an overall entry that is in no pool and not in the gamemaster.
    OverallMove(String),
    /// A data file that does not decode, or a read that failed.
    Data(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Canceled => write!(f, "ranker: run canceled"),
            Error::UnknownCup(c) => write!(f, "ranker: unknown cup {c:?}"),
            Error::NoRankingData(s) => write!(f, "ranker: no ranking data {s}"),
            Error::EmptyRanking => write!(f, "ranker: empty pokemon list"),
            Error::MissingMove(s) => write!(f, "ranker: {s}: no fast move or first charged move"),
            Error::NoExtraUsage(p, o) => write!(
                f,
                "ranker: {p} vs {o}: move usage without extra charged moves"
            ),
            Error::TargetIndex(t, n) => {
                write!(f, "ranker: target {t} of {n} has no ranked pokemon")
            }
            Error::Roster(e) => write!(f, "ranker: {e}"),
            Error::Battle(e) => write!(f, "ranker: {e}"),
            Error::Pokemon(s, e) => write!(f, "ranker: {s}: {e}"),
            Error::PipelineScenarios => write!(
                f,
                "ranker: the scenario ranking did not give the five scenario rankings of the overall ranking"
            ),
            Error::OverallLength(c, n, leads) => {
                write!(f, "ranker: overall: {c} has {n} entries, leads {leads}")
            }
            Error::OverallSpecies(s) => write!(f, "ranker: overall entry for unknown species {s}"),
            Error::OverallMove(s) => write!(f, "ranker: overall moveset move {s}"),
            Error::Data(s) => write!(f, "ranker: {s}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<roster::Error> for Error {
    fn from(e: roster::Error) -> Self {
        Error::Roster(e)
    }
}

impl From<battle::Error> for Error {
    fn from(e: battle::Error) -> Self {
        Error::Battle(e)
    }
}

/// Rank one cup at the selected CP. Each run starts with a new Pokemon list.
pub fn run<'gm>(
    gm: &'gm GameMaster,
    cfg: &Config,
    opt: RunOptions,
) -> Result<RunResult<'gm>, Error> {
    run_observed(gm, cfg, opt, None)
}

/// Follows a run and can stop it. The threads of the run call it.
pub trait RunObserver: Sync {
    /// Whether the run must stop. The run then returns `Error::Canceled`.
    fn canceled(&self) -> bool;
    /// `done` of the `total` Pokemon of a scenario have their battles.
    fn progress(&self, scenario: &str, done: usize, total: usize);
}

/// `run` with an observer.
pub fn run_observed<'gm>(
    gm: &'gm GameMaster,
    cfg: &Config,
    opt: RunOptions,
    observer: Option<&dyn RunObserver>,
) -> Result<RunResult<'gm>, Error> {
    check_canceled(observer)?;
    let setup = Setup::new(gm, cfg)?;
    let lists = lists::build(gm, &setup, cfg)?;
    let workers = opt.workers.map_or_else(
        || workers::default_workers(lists.list.len(), lists.targets.len()),
        NonZeroUsize::get,
    );
    let ranker = commit::Ranker::new(&setup, lists);
    workers::rank(&ranker, workers, opt, observer)
}

fn check_canceled(observer: Option<&dyn RunObserver>) -> Result<(), Error> {
    match observer {
        Some(o) if o.canceled() => Err(Error::Canceled),
        _ => Ok(()),
    }
}

/// The Pokemon that a run can rank, in the order of the run and with the moves of the run.
pub fn pokemon<'gm>(gm: &'gm GameMaster, cfg: &Config) -> Result<Vec<Pokemon<'gm>>, Error> {
    let setup = Setup::new(gm, cfg)?;
    Ok(lists::build(gm, &setup, cfg)?.list)
}

/// The species ids of `pokemon`.
pub fn pokemon_list(gm: &GameMaster, cfg: &Config) -> Result<Vec<String>, Error> {
    let list = pokemon(gm, cfg)?;
    Ok(list.into_iter().map(|p| p.species_id).collect())
}

/// The settings of a run that every scenario reads: the cup (with `Config::exclude_low`), the league, the
/// deduplicated override sets and the scenarios.
pub(crate) struct Setup<'c> {
    pub cp: i32,
    pub cup: Cup,
    pub level_cap: f64,
    pub mode: MoveSelectMode,
    /// One set per (league, cup): the place of the first set, the entries of the last one.
    pub overrides: Vec<OverrideSet>,
    pub scenarios: Vec<Scenario>,
    pub ranking_data: Option<&'c [RankingEntry]>,
}

impl<'c> Setup<'c> {
    /// `newRunRanker` and `setLoopCup`. A cup that is not custom must be in the gamemaster: a level cap of the
    /// gamemaster cup applies, then the level cap of the given cup (the battle uses the given cup).
    fn new(gm: &GameMaster, cfg: &'c Config) -> Result<Setup<'c>, Error> {
        let mut cup = cfg.cup.clone();
        if let Some(x) = cfg.exclude_low {
            cup.exclude_low_pokemon = x;
        }
        if cfg.move_select_mode == MoveSelectMode::Force && cfg.ranking_data.is_none() {
            return Err(Error::NoRankingData(format!("for {}/{}", cup.name, cfg.cp)));
        }
        let mut level_cap = DEFAULT_LEVEL_CAP;
        if cup.name != CUSTOM_CUP {
            let c = gm
                .cup_by_name(&cup.name)
                .ok_or_else(|| Error::UnknownCup(cup.name.clone()))?;
            if let Some(l) = level_cap_of(c) {
                level_cap = l;
            }
        }
        if let Some(l) = level_cap_of(&cup) {
            level_cap = l;
        }

        let mut overrides: Vec<OverrideSet> = Vec::new();
        for s in &cfg.overrides {
            match overrides
                .iter_mut()
                .find(|o| o.league == s.league && o.cup == s.cup)
            {
                Some(o) => o.pokemon.clone_from(&s.pokemon),
                None => overrides.push(s.clone()),
            }
        }

        let mut scenarios = cfg
            .scenarios
            .clone()
            .unwrap_or_else(|| gm.ranking_scenarios.clone());
        if cfg.move_select_mode == MoveSelectMode::Auto {
            // Only one scenario for move generation.
            scenarios.truncate(1);
        }
        Ok(Setup {
            cp: cfg.cp,
            cup,
            level_cap,
            mode: cfg.move_select_mode,
            overrides,
            scenarios,
            ranking_data: cfg.ranking_data.as_deref(),
        })
    }

    /// The arena of the league, without an opponent.
    pub fn arena(&self) -> Arena {
        Arena::new(self.cp, self.level_cap)
    }

    /// A new battle of the league.
    pub fn battle(&self) -> Battle {
        let mut b = Battle::new();
        b.cp = self.cp;
        b.level_cap = self.level_cap;
        b
    }

    pub fn is_custom(&self) -> bool {
        self.cup.name == CUSTOM_CUP
    }

    /// The override set of the run's league and cup.
    pub fn cup_overrides(&self) -> Option<&OverrideSet> {
        self.overrides
            .iter()
            .find(|o| o.league == self.cp && o.cup == self.cup.name)
    }
}

/// The level cap of a cup, when it has one.
fn level_cap_of(c: &Cup) -> Option<f64> {
    c.level_cap.filter(|&l| l != 0.0)
}

/// The list of the Pokemon of a run, with the list index of each target.
pub(crate) struct Lists<'gm> {
    pub list: Vec<Pokemon<'gm>>,
    pub targets: Vec<usize>,
}
