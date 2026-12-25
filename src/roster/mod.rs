//! The Pokemon list of a cup and the moveset overrides.
//!
//! The cup filters count matches (`filters_matched` against `required_filters`): +1 per matching tag, move or
//! move type value, +len(filters) for an id match. Do not reduce the counters to booleans.

mod filter;
mod overrides;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::fmt;

pub use overrides::override_moveset;

use crate::gamemaster::{Cup, Filter, GameMaster, OverrideSet, PokemonData, RankingEntry, Rules};
use crate::pokemon::{
    self, Arena, CPMS, MoveSlot, NUM_CPMS, Pokemon, auto_select_moves, select_extra_move,
    select_move,
};
use filter::{passes_filters, reads_move_pools};
use overrides::apply_override;

/// The options of `filtered_list`.
#[derive(Clone, Copy, Debug)]
pub struct ListOptions<'a> {
    pub include: &'a [Filter],
    pub exclude: &'a [Filter],
    /// Selects the moves (force mode); `None` keeps the default moves. An empty list makes every Pokemon use
    /// `auto_select_moves`.
    pub ranking_data: Option<&'a [RankingEntry]>,
    /// `None` = no override sets.
    pub overrides: Option<&'a [OverrideSet]>,
    /// Leave out the Pokemon below the stat product floor of the league (default true).
    pub exclude_by_stat_product: bool,
}

impl Default for ListOptions<'_> {
    fn default() -> Self {
        ListOptions {
            include: &[],
            exclude: &[],
            ranking_data: None,
            overrides: None,
            exclude_by_stat_product: true,
        }
    }
}

/// An error of the list: a Pokemon error, with the species and the step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Building a Pokemon.
    New(pokemon::Error),
    /// A ranking entry without a fast or charged move usage.
    NoRankingMoves(String),
    /// The moves of a ranking entry.
    Ranking(String, pokemon::Error),
    /// `auto_select_moves` for a species with no ranking entry.
    AutoSelect(String, pokemon::Error),
    /// An override entry.
    Override(String, pokemon::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::New(e) => write!(f, "roster: {e}"),
            Error::NoRankingMoves(s) => write!(
                f,
                "roster: ranking entry {s}: no fast or charged move usage"
            ),
            Error::Ranking(s, e) => write!(f, "roster: ranking entry {s}: {e}"),
            Error::AutoSelect(s, e) => write!(f, "roster: autoSelectMoves {s}: {e}"),
            Error::Override(s, e) => write!(f, "roster: override {s}: {e}"),
        }
    }
}

impl std::error::Error for Error {}

// The stat product floors by league (hp * atk * def / 1000).
const MIN_STATS_DEFAULT: f64 = 4900.0;
const MIN_STATS_500: f64 = 0.0;
const MIN_STATS_1500: f64 = 1370.0;
const MIN_STATS_2500: f64 = 2800.0;
const STAT_DIVISOR: f64 = 1000.0;

/// `FilteredList`: the Pokemon list of the arena's league and of the cup (`None` is the "all" cup), in
/// gamemaster order: a new Pokemon (index 0) of each gamemaster entry that is released, has the stat product of
/// the league (or a tag that exempts it), and passes the cup filters. Only the entries that pass the checks of
/// the entry alone are built.
///
/// Every kept Pokemon gets weight modifier 1. With ranking data, the moves come from the first ranking entry
/// of the species (usage order as stored) or, for a species with no entry, from `auto_select_moves`. The
/// overrides are applied last.
pub fn filtered_list<'gm>(
    gm: &'gm GameMaster,
    arena: &Arena,
    cup: Option<&Cup>,
    o: &ListOptions,
) -> Result<Vec<Pokemon<'gm>>, Error> {
    filtered_species(gm, arena, cup, o, None)
}

/// Apply the ranker's species selection before building stats and move pools.
pub(crate) fn filtered_species<'gm>(
    gm: &'gm GameMaster,
    arena: &Arena,
    cup: Option<&Cup>,
    o: &ListOptions,
    species: Option<&[String]>,
) -> Result<Vec<Pokemon<'gm>>, Error> {
    let selected = species.map(|ids| ids.iter().map(String::as_str).collect::<HashSet<_>>());
    let c = Checks::new(gm, arena, cup, o);

    let ranked = (o.ranking_data).map(|list| first_by_species(list, |r| r.species_id.as_str()));
    let set = (o.overrides.unwrap_or_default().iter())
        .find(|s| s.league == c.cp && s.cup == c.cup_name)
        .map_or(&[][..], |s| s.pokemon.as_slice());
    let overrides = first_by_species(set, |e| e.species_id.as_str());

    let mut list = Vec::with_capacity(selected.as_ref().map_or(256, HashSet::len));
    for data in &gm.pokemon {
        // Match Pokemon::new's species ID, including entries with an "_xl" alias.
        let normalized;
        let mut id = data.species_id.as_str();
        if id.contains("_xl") {
            normalized = id.replacen("_xl", "", 1);
            id = &normalized;
        }
        if selected.as_ref().is_some_and(|ids| !ids.contains(id)) {
            continue;
        }
        let Some(mut p) = c.check(data, id)? else {
            continue;
        };
        p.weight_modifier = 1.0;
        if let Some(ranked) = &ranked {
            match ranked.get(p.species_id.as_str()) {
                Some(r) => select_from_ranking(&mut p, r, arena)?,
                None => auto_select_moves(&mut p, 2, arena)
                    .map_err(|e| Error::AutoSelect(p.species_id.clone(), e))?,
            }
        }
        if let Some(entry) = overrides.get(p.species_id.as_str()) {
            apply_override(&mut p, entry, arena)
                .map_err(|e| Error::Override(p.species_id.clone(), e))?;
        }
        list.push(p);
    }
    Ok(list)
}

/// The first item of each species.
pub(crate) fn first_by_species<T>(items: &[T], id: impl Fn(&T) -> &str) -> HashMap<&str, &T> {
    let mut index = HashMap::with_capacity(items.len());
    for item in items {
        index.entry(id(item)).or_insert(item);
    }
    index
}

/// A rule of `filtered_list` that leaves a Pokemon out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exclusion {
    /// The Pokemon is not released.
    Unreleased,
    /// The game master bans the Pokemon below CP 2500.
    LeagueBan,
    /// A second entry of a species, for the cups that use its other moves.
    Duplicate,
    /// The stat product is below the floor of the league.
    StatProduct,
    /// A Shadow Pokemon that would need a level below 8 at CP 500.
    ShadowLevel,
    /// The include and exclude filters of the cup.
    Filters,
}

/// Every rule that leaves the species out of `filtered_list` with the same arguments. The list has the species
/// when there is none.
pub fn exclusions(
    gm: &GameMaster,
    arena: &Arena,
    cup: Option<&Cup>,
    o: &ListOptions,
    species_id: &str,
) -> Result<Vec<Exclusion>, Error> {
    let c = Checks::new(gm, arena, cup, o);
    let p = c.build(species_id)?;
    let rules = [
        (Exclusion::Unreleased, !p.data.released),
        (Exclusion::LeagueBan, c.banned(&p.species_id)),
        (Exclusion::Duplicate, c.duplicate(p.data)),
        (Exclusion::StatProduct, !c.has_stat_product(&p)),
        (Exclusion::ShadowLevel, c.shadow_too_low(&p)),
        (
            Exclusion::Filters,
            !c.passes(p.data, &p.species_id, Some(&p)),
        ),
    ];
    Ok(rules
        .into_iter()
        .filter_map(|(rule, excluded)| excluded.then_some(rule))
        .collect())
}

/// The checks of the list of one arena and set of cup filters.
struct Checks<'a, 'gm> {
    gm: &'gm GameMaster,
    arena: &'a Arena,
    cp: i32,
    cup_name: &'a str,
    /// The cup's includeLowStatProduct: no stat product check.
    low_stat: bool,
    min_stats: f64,
    filters: [&'a [Filter]; 2],
    /// A filter reads the move pools of the built Pokemon.
    pool_filters: bool,
}

impl<'a, 'gm> Checks<'a, 'gm> {
    fn new(
        gm: &'gm GameMaster,
        arena: &'a Arena,
        cup: Option<&'a Cup>,
        o: &ListOptions<'a>,
    ) -> Self {
        let filters = [o.include, o.exclude];
        Checks {
            gm,
            arena,
            cp: arena.cp,
            cup_name: cup.map_or("all", |c| c.name.as_str()),
            low_stat: cup.is_some_and(|c| c.include_low_stat_product),
            min_stats: if o.exclude_by_stat_product {
                stat_floor(arena.cp)
            } else {
                0.0
            },
            filters,
            pool_filters: reads_move_pools(&filters),
        }
    }

    /// Whether the list keeps the gamemaster entry: the Pokemon when it does. The checks of the entry alone
    /// run first, so an entry that they decide is not built. Else the Pokemon is built (`new` at index 0, then
    /// `initialize(true)`) and the other checks run on it.
    fn check(&self, data: &'gm PokemonData, id: &str) -> Result<Option<Pokemon<'gm>>, Error> {
        if let Some(d) = self.gm.pokemon_by_id(id)
            && !self.may_keep(d, id)
        {
            return Ok(None);
        }
        let p = self.build(&data.species_id)?;
        let keep = self.has_stat_product(&p)
            && !self.shadow_too_low(&p)
            && (!self.pool_filters || self.passes(p.data, &p.species_id, Some(&p)));
        Ok(keep.then_some(p))
    }

    /// The Pokemon of an entry at the CP and the level cap of the arena.
    fn build(&self, species_id: &str) -> Result<Pokemon<'gm>, Error> {
        let mut p = Pokemon::new(self.gm, species_id, 0, self.arena).map_err(Error::New)?;
        p.initialize_at_cp(self.arena).map_err(Error::New)?;
        Ok(p)
    }

    /// The checks that read only the gamemaster entry. False when the entry fails one of them.
    fn may_keep(&self, d: &PokemonData, id: &str) -> bool {
        d.released
            && !self.banned(id)
            && !self.duplicate(d)
            && (self.pool_filters || self.passes(d, id, None))
            && (self.low_stat
                || stat_exempt(&d.tags, self.cp)
                || max_stat_product(d) >= self.min_stats)
    }

    fn banned(&self, id: &str) -> bool {
        self.cp < 2500 && self.gm.great_league_ineligible.iter().any(|g| g == id)
    }

    /// Whether the entry is a duplicate that this league and cup do not use.
    fn duplicate(&self, d: &PokemonData) -> bool {
        let cup_with = |cups: &[&str]| self.cp == 1500 && cups.contains(&self.cup_name);
        let great = d.has_tag("duplicate1500");
        match self.gm.rules {
            Rules::PvPoke => {
                d.has_tag("duplicateeuic") && self.cup_name != "euic2027"
                    || great && !cup_with(&["all", "retro"])
            }
            Rules::PvPRank => great && !cup_with(&["all", "retro", "halloween"]),
        }
    }

    /// Whether p has the stat product of the league or a tag that exempts it, or the cup does not ask for it.
    fn has_stat_product(&self, p: &Pokemon) -> bool {
        let stats = f64::from(p.stats.hp) * p.stats.atk * p.stats.def / STAT_DIVISOR;
        self.low_stat || stats >= self.min_stats || stat_exempt(&p.data.tags, self.cp)
    }

    /// Shadows that cannot reach a low enough level are banned from Little Cup.
    fn shadow_too_low(&self, p: &Pokemon) -> bool {
        self.cp == 500 && p.data.has_tag("shadow") && p.level < 8.0
    }

    fn passes(&self, d: &PokemonData, id: &str, p: Option<&Pokemon>) -> bool {
        passes_filters(d, id, p, self.cp, &self.filters)
    }
}

/// The moves of a ranking entry: the top fast move, the top two charged moves and the top extra charged move
/// (when the Pokemon can use one).
fn select_from_ranking(p: &mut Pokemon, r: &RankingEntry, arena: &Arena) -> Result<(), Error> {
    let u = &r.moves;
    let (Some(fast), Some(charged)) = (u.fast_moves.first(), u.charged_moves.first()) else {
        return Err(Error::NoRankingMoves(p.species_id.clone()));
    };
    let mut select = || {
        select_move(p, MoveSlot::Fast, &fast.move_id, 0, false, arena)?;
        select_move(p, MoveSlot::Charged, &charged.move_id, 0, false, arena)?;
        if let Some(second) = u.charged_moves.get(1) {
            select_move(p, MoveSlot::Charged, &second.move_id, 1, false, arena)?;
        }
        select_extra_move(p, u.extra_charged_moves.first().map(|m| &m.move_id), arena)
    };
    select().map_err(|e| Error::Ranking(p.species_id.clone(), e))
}

/// The stat product floor of the league of CP cp.
fn stat_floor(cp: i32) -> f64 {
    match cp {
        500 => MIN_STATS_500,
        1500 => MIN_STATS_1500,
        2500 => MIN_STATS_2500,
        _ => MIN_STATS_DEFAULT,
    }
}

/// Whether a Pokemon with these tags is exempt from the stat product floor of the league of CP cp.
fn stat_exempt(tags: &[String], cp: i32) -> bool {
    let has = |t: &str| tags.iter().any(|s| s == t);
    cp == 1500 && has("include1500")
        || cp == 2500 && has("include2500")
        || cp == 10000 && has("include10000")
        || has("mega")
}

/// The highest stat product of a Pokemon that `new` and `initialize(true)` build from d, in every league: the
/// stat product at the highest CP multiplier with the highest IV of d. It is +inf for an entry with a base stat
/// that is negative or NaN or with a negative default IV.
fn max_stat_product(d: &PokemonData) -> f64 {
    let s = d.base_stats;
    if !(s.atk >= 0.0 && s.def >= 0.0 && s.hp >= 0.0) {
        return f64::INFINITY;
    }
    let mut iv = 15;
    for c in d.default_ivs.values() {
        if c.atk.min(c.def).min(c.hp) < 0 {
            return f64::INFINITY;
        }
        iv = iv.max(c.atk).max(c.def).max(c.hp);
    }
    let iv = f64::from(iv);
    let cpm = CPMS[NUM_CPMS - 1];
    let hp = (cpm * (s.hp + iv)).floor().max(10.0);
    hp * (cpm * (s.atk + iv)) * (cpm * (s.def + iv)) / STAT_DIVISOR
}
