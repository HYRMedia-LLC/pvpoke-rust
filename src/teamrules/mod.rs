//! Check a team against the team rules of a cup: the rules that one Pokemon cannot break alone, only a team.
//!
//! The rules: one species group per team, a mega limit, factions (every member fits one faction), limits on pools
//! (at most or at least n members of a pool), slots (each member fills its own slot), no shared type, and a point
//! budget. A cup gives them in its "teamRules" object; `parse` also reads the older cup fields "tierRules",
//! "restrictedPokemon", "restrictedPicks" and "slots".
//!
//! A caller turns its own species value into a `Species`, and `Rules::entry` turns that into the plain values
//! that `Rules::check` reads.

mod check;
mod parse;

#[cfg(test)]
mod tests;

pub use check::Reason;
pub use parse::{ParseError, PoolError, PoolField, RuleFields, parse, parse_json};

use crate::gamemaster::base_id;

/// The team size of a check when the caller gives none: 6.
pub const DEFAULT_SIZE: usize = 6;

/// The most factions, limits or slots of one rule set: a member keeps them in a 64-bit mask.
const MAX_POOLS: usize = 64;

/// The limit names of the rules that the older cup fields and the defaults make.
pub const LIMIT_MEGA: &str = "mega";
pub const LIMIT_RESTRICTED: &str = "restricted";

/// The team rules of one cup. `Rules::default()` has no rules; `parse` gives the default rules (one species
/// group, one mega). The caller gives the team size of a check: 6 registered Pokemon, or 3 for a battle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    /// Two members cannot share a species group (`group_key`). `parse` always sets it (a rule of the
    /// game). A caller can turn it off.
    pub unique_species: bool,
    /// Two members cannot share a type.
    pub unique_types: bool,
    /// When not empty, every member fits one faction (a Pokemon that fits two factions can join either).
    pub factions: Vec<Pool>,
    /// The at-most and at-least counts of pools. The mega limit is the first (`LIMIT_MEGA`).
    pub limits: Vec<Limit>,
    /// When not empty, each member fills one slot that lists it, and no two members fill one slot.
    pub slots: Vec<Pool>,
    pub points: Option<Points>,
}

/// A named set of Pokemon: a Pokemon is in the pool when it matches every filter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pool {
    pub name: String,
    pub filters: Vec<Filter>,
}

/// The count rule of one pool.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub pool: Pool,
    pub min: i32,
    /// `None` = no maximum.
    pub max: Option<i32>,
}

/// A point budget: a member costs the points of the first cost pool that it is in, else `floor`.
#[derive(Clone, Debug, PartialEq)]
pub struct Points {
    pub budget: f64,
    pub floor: f64,
    pub costs: Vec<Cost>,
}

/// The points of one pool.
#[derive(Clone, Debug, PartialEq)]
pub struct Cost {
    pub points: f64,
    pub pool: Pool,
}

/// What a pool filter matches, in the grammar of the cup filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    /// A Pokemon of one of the types.
    Type,
    /// A Pokemon with one of the tags.
    Tag,
    /// One of the species ids, also in the Shadow and XS forms.
    Id,
    /// In one of the dex ranges (the values in pairs).
    Dex,
}

/// One pool filter: its values as lower-case text and, for the values that are numbers, as numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    pub kind: FilterKind,
    pub text: Vec<String>,
    pub nums: Vec<f64>,
}

/// A Pokemon as the rules read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Species<'a> {
    pub id: &'a str,
    /// `group_key` of the Pokemon.
    pub group: String,
    pub dex: i32,
    /// "none" counts as no type.
    pub types: Vec<&'a str>,
    pub tags: &'a [String],
}

/// A `Species` with the rules evaluated: the plain values that `Rules::check` reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub id: String,
    pub group: String,
    /// Lower case, without "none".
    pub types: Vec<String>,
    /// Bit i: the Pokemon fits faction i.
    pub factions: u64,
    /// Bit i: the Pokemon is in the pool of limit i.
    pub limits: u64,
    /// Bit i: slot i lists the Pokemon.
    pub slots: u64,
    pub cost: f64,
}

/// The species group of a Pokemon: the dex number, else the original form, else the alias, else the
/// species id. Two members with one key cannot share a team.
pub fn group_key(dex: i32, original_form_id: &str, alias_id: &str, species_id: &str) -> String {
    let (original, alias) = (original_form_id.trim(), alias_id.trim());
    if dex > 0 {
        format!("dex:{dex}")
    } else if !original.is_empty() {
        format!("original:{}", original.to_lowercase())
    } else if !alias.is_empty() {
        format!("alias:{}", alias.to_lowercase())
    } else {
        format!("species:{}", species_id.to_lowercase())
    }
}

/// Whether a sum of costs is over the budget. The costs are decimal numbers, so their binary sum has a small
/// rounding error: a sum within 8 rounding steps of the budget is equal to it.
pub fn over_budget(points: f64, budget: f64) -> bool {
    points - budget > 8.0 * f64::EPSILON * points
}

/// A sum of costs without its binary rounding error, for an answer (never -0).
pub fn decimal_points(points: f64) -> f64 {
    libm::round(points * 1e6) / 1e6 + 0.0
}

/// The limit of Mega and Primal Pokemon.
fn mega_limit(max_megas: i32) -> Limit {
    Limit {
        pool: Pool {
            name: LIMIT_MEGA.to_string(),
            filters: vec![text_filter(FilterKind::Tag, &["mega", "primal"])],
        },
        min: 0,
        max: Some(max_megas),
    }
}

/// A pool of species ids (an empty list is an empty pool).
fn id_pool(name: &str, ids: &[String]) -> Pool {
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    Pool {
        name: name.to_string(),
        filters: vec![text_filter(FilterKind::Id, &ids)],
    }
}

fn text_filter(kind: FilterKind, values: &[&str]) -> Filter {
    Filter {
        kind,
        text: values.iter().map(|v| v.to_lowercase()).collect(),
        nums: Vec::new(),
    }
}

impl Pool {
    /// Whether s is in the pool (a pool without filters has no Pokemon).
    pub fn has(&self, s: &Species) -> bool {
        !self.filters.is_empty() && self.filters.iter().all(|f| f.matches(s))
    }
}

impl Filter {
    fn matches(&self, s: &Species) -> bool {
        let has = |t: &str| self.text.contains(&t.to_lowercase());
        match self.kind {
            FilterKind::Type => s.types.iter().any(|t| has(t)),
            FilterKind::Tag => s.tags.iter().any(|t| has(t)),
            FilterKind::Id => {
                let id = s.id.to_lowercase();
                self.text.iter().any(|t| *t == id || *t == base_id(&id))
            }
            FilterKind::Dex => {
                let d = f64::from(s.dex);
                self.nums
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .any(|[lo, hi]| d >= *lo && d <= *hi)
            }
        }
    }
}

impl Rules {
    /// The size of a full team: 6.
    pub fn team_size(&self) -> usize {
        DEFAULT_SIZE
    }

    /// The rules evaluated for one Pokemon.
    pub fn entry(&self, s: &Species) -> Entry {
        let mask = |pools: &mut dyn Iterator<Item = &Pool>| {
            pools
                .enumerate()
                .filter(|(_, p)| p.has(s))
                .fold(0u64, |m, (i, _)| m | 1 << i)
        };
        let cost = self.points.as_ref().map_or(0.0, |pts| {
            pts.costs
                .iter()
                .find(|c| c.pool.has(s))
                .map_or(pts.floor, |c| c.points)
        });
        Entry {
            id: s.id.to_string(),
            group: s.group.clone(),
            types: s
                .types
                .iter()
                .map(|t| t.to_lowercase())
                .filter(|t| !t.is_empty() && t != "none")
                .collect(),
            factions: mask(&mut self.factions.iter()),
            limits: mask(&mut self.limits.iter().map(|l| &l.pool)),
            slots: mask(&mut self.slots.iter()),
            cost,
        }
    }

    /// The point budget (0: no points).
    pub fn max_points(&self) -> f64 {
        self.points.as_ref().map_or(0.0, |p| p.budget)
    }

    /// The limit of a name (`LIMIT_MEGA`, `LIMIT_RESTRICTED` or a teamRules limit).
    pub fn limit(&self, name: &str) -> Option<&Limit> {
        self.limits.iter().find(|l| l.pool.name == name)
    }

    /// Whether e is in the pool of the first limit of a name.
    pub fn in_limit(&self, e: &Entry, name: &str) -> bool {
        self.limits
            .iter()
            .position(|l| l.pool.name == name)
            .is_some_and(|i| e.limits & (1 << i) != 0)
    }

    /// Whether a team can have e at all: it fits a faction and a slot (when the rules have them).
    pub fn fits(&self, e: &Entry) -> bool {
        (self.factions.is_empty() || e.factions != 0) && (self.slots.is_empty() || e.slots != 0)
    }
}
