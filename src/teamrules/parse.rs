//! The team rules of a cup from its JSON fields.
//!
//! JSON null counts as an absent field. The older fields count as absent when they are malformed; a malformed
//! "teamRules" object (an unknown field, a wrong type, a broken rule) is an error.

use std::fmt;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{
    Cost, Filter, FilterKind, LIMIT_MEGA, LIMIT_RESTRICTED, Limit, MAX_POOLS, Points, Pool, Rules,
    id_pool, mega_limit,
};
use crate::gamemaster::Cup;

/// The team rule fields of a cup object.
#[derive(Clone, Copy, Debug, Default)]
pub struct RuleFields<'a> {
    pub team_rules: Option<&'a Value>,
    pub tier_rules: Option<&'a Value>,
    pub restricted_pokemon: Option<&'a Value>,
    pub restricted_picks: Option<&'a Value>,
    pub slots: Option<&'a Value>,
}

impl<'a> RuleFields<'a> {
    /// The fields of a decoded cup.
    pub fn of_cup(c: &'a Cup) -> RuleFields<'a> {
        RuleFields {
            team_rules: c.team_rules.as_ref(),
            tier_rules: c.tier_rules.as_ref(),
            restricted_pokemon: c.restricted_pokemon.as_ref(),
            restricted_picks: c.restricted_picks.as_ref(),
            slots: c.slots.as_ref(),
        }
    }

    /// The fields of a JSON value: a value that is not an object has none.
    pub fn of_value(v: &'a Value) -> RuleFields<'a> {
        let field = |k: &str| v.get(k).filter(|x| !x.is_null());
        RuleFields {
            team_rules: field("teamRules"),
            tier_rules: field("tierRules"),
            restricted_pokemon: field("restrictedPokemon"),
            restricted_picks: field("restrictedPicks"),
            slots: field("slots"),
        }
    }
}

/// The list of a rule that holds pools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolField {
    Factions,
    Limits,
    Slots,
    Costs,
}

/// A pool of a "teamRules" object that is not valid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PoolError {
    NoFilter,
    /// Filter `filter` has a filterType other than type, tag, id or dex.
    FilterType {
        filter: usize,
        found: String,
    },
    /// A value of filter `filter` is not a string or a number.
    Value {
        filter: usize,
    },
    /// The dex filter `filter` does not have number values in pairs.
    DexPairs {
        filter: usize,
    },
}

/// A "teamRules" object that is not valid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Not the shape of a "teamRules" object (the decoder's message).
    Json(String),
    /// The points in teamRules.points and in tierRules.
    PointsTwice,
    /// The slots in teamRules.slots and in slots.
    SlotsTwice,
    NegativeMaxMegas,
    Pool {
        field: PoolField,
        index: usize,
        error: PoolError,
    },
    /// A limit takes the name of the mega or restricted limit.
    ReservedLimitName {
        index: usize,
        name: String,
    },
    /// A limit without 0 <= min <= max.
    LimitRange {
        index: usize,
    },
    /// A budget that is not above 0, or a negative floor.
    PointsBudget,
    NegativeCost {
        index: usize,
    },
    TooManyPools,
    TooManyLimits,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "teamRules: ")?;
        match self {
            ParseError::Json(e) => write!(f, "{e}"),
            ParseError::PointsTwice => {
                write!(
                    f,
                    "give the points in teamRules.points or in tierRules, not both"
                )
            }
            ParseError::SlotsTwice => {
                write!(f, "give the slots in teamRules.slots or in slots, not both")
            }
            ParseError::NegativeMaxMegas => write!(f, "maxMegas is 0 or more"),
            ParseError::Pool {
                field,
                index,
                error,
            } => {
                let name = match field {
                    PoolField::Factions => "factions",
                    PoolField::Limits => "limits",
                    PoolField::Slots => "slots",
                    PoolField::Costs => "points.costs",
                };
                write!(f, "{name}[{index}]: ")?;
                match error {
                    PoolError::NoFilter => write!(f, "a pool needs a filter"),
                    PoolError::FilterType { filter, found } => write!(
                        f,
                        "pool[{filter}]: filterType is type, tag, id or dex, not {found:?}"
                    ),
                    PoolError::Value { filter } => {
                        write!(f, "pool[{filter}]: a value is a string or a number")
                    }
                    PoolError::DexPairs { filter } => write!(
                        f,
                        "pool[{filter}]: a dex filter has number values in pairs (ranges)"
                    ),
                }
            }
            ParseError::ReservedLimitName { index, name } => write!(
                f,
                "limits[{index}]: the name {name:?} is taken (use maxMegas or restrictedPicks)"
            ),
            ParseError::LimitRange { index } => write!(f, "limits[{index}]: 0 <= min <= max"),
            ParseError::PointsBudget => write!(f, "points: budget above 0, floor 0 or more"),
            ParseError::NegativeCost { index } => {
                write!(f, "points.costs[{index}]: points are 0 or more")
            }
            ParseError::TooManyPools => write!(f, "at most {MAX_POOLS} factions or slots"),
            ParseError::TooManyLimits => write!(f, "at most {MAX_POOLS} limits"),
        }
    }
}

impl std::error::Error for ParseError {}

/// The older "tierRules" field.
#[derive(Deserialize)]
struct TierRules {
    max: Option<f64>,
    floor: Option<f64>,
    tiers: Option<Vec<Tier>>,
}

#[derive(Deserialize)]
struct Tier {
    points: Option<f64>,
    pokemon: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct LegacySlot {
    pokemon: Option<Vec<String>>,
}

/// The "teamRules" object.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TeamRulesJson {
    unique_types: Option<bool>,
    max_megas: Option<i32>,
    factions: Option<Vec<PoolJson>>,
    limits: Option<Vec<LimitJson>>,
    slots: Option<Vec<PoolJson>>,
    points: Option<PointsJson>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PoolJson {
    name: Option<String>,
    pool: Option<Vec<FilterJson>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LimitJson {
    name: Option<String>,
    pool: Option<Vec<FilterJson>>,
    min: Option<i32>,
    max: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PointsJson {
    budget: Option<f64>,
    floor: Option<f64>,
    costs: Option<Vec<CostJson>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CostJson {
    points: Option<f64>,
    pool: Option<Vec<FilterJson>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FilterJson {
    filter_type: Option<String>,
    values: Option<Vec<Value>>,
}

/// An older field: `None` when it is absent or malformed.
fn legacy<T: DeserializeOwned>(v: Option<&Value>) -> Option<T> {
    v.and_then(|v| T::deserialize(v).ok())
}

/// The team rules of a cup from its name and its rule fields. The defaults: one species group per team
/// and one mega; PvPoke's Labyrinth Cup (by name) has no two members of one type.
pub fn parse(cup_name: &str, fields: &RuleFields) -> Result<Rules, ParseError> {
    let mut r = Rules {
        unique_species: true,
        unique_types: cup_name == "labyrinth",
        limits: vec![mega_limit(1)],
        ..Rules::default()
    };
    let tier_rules: Option<TierRules> = legacy(fields.tier_rules);
    let restricted: Option<Vec<String>> = legacy(fields.restricted_pokemon);
    let picks: Option<f64> = legacy(fields.restricted_picks);
    let slots: Option<Vec<LegacySlot>> = legacy(fields.slots);

    if let Some(t) = &tier_rules {
        let costs = t.tiers.iter().flatten().map(|tier| Cost {
            points: tier.points.unwrap_or(0.0),
            pool: id_pool("", tier.pokemon.as_deref().unwrap_or_default()),
        });
        r.points = Some(Points {
            budget: t.max.unwrap_or(0.0),
            floor: t.floor.unwrap_or(0.0),
            costs: costs.collect(),
        });
    }
    if let Some(n) = picks {
        // A restricted pick count is a whole number; the fraction is dropped, and a negative count has no maximum.
        let max = n as i32;
        r.limits.push(Limit {
            pool: id_pool(LIMIT_RESTRICTED, restricted.as_deref().unwrap_or_default()),
            min: 0,
            max: (max >= 0).then_some(max),
        });
    }
    let has_legacy_slots = slots.as_ref().is_some_and(|s| !s.is_empty());
    for (i, s) in slots.iter().flatten().enumerate() {
        let name = format!("slot {}", i + 1);
        r.slots
            .push(id_pool(&name, s.pokemon.as_deref().unwrap_or_default()));
    }
    if let Some(t) = fields.team_rules {
        if !t.is_object() {
            return Err(ParseError::Json("teamRules is not an object".to_string()));
        }
        let t = TeamRulesJson::deserialize(t).map_err(|e| ParseError::Json(e.to_string()))?;
        team_rules(&mut r, t, tier_rules.is_some(), has_legacy_slots)?;
    }
    if r.factions.len() > MAX_POOLS || r.slots.len() > MAX_POOLS {
        return Err(ParseError::TooManyPools);
    }
    if r.limits.len() > MAX_POOLS {
        return Err(ParseError::TooManyLimits);
    }
    Ok(r)
}

/// `parse` from the JSON bytes of a cup object. Empty bytes, or bytes that are not a JSON object, give the
/// default rules.
pub fn parse_json(cup_name: &str, cup: &[u8]) -> Result<Rules, ParseError> {
    let v: Value = serde_json::from_slice(cup).unwrap_or(Value::Null);
    parse(cup_name, &RuleFields::of_value(&v))
}

fn team_rules(
    r: &mut Rules,
    t: TeamRulesJson,
    has_tier_rules: bool,
    has_legacy_slots: bool,
) -> Result<(), ParseError> {
    if t.points.is_some() && has_tier_rules {
        return Err(ParseError::PointsTwice);
    }
    let slots = t.slots.unwrap_or_default();
    if !slots.is_empty() && has_legacy_slots {
        return Err(ParseError::SlotsTwice);
    }
    r.unique_types |= t.unique_types.unwrap_or(false);
    if let Some(m) = t.max_megas {
        if m < 0 {
            return Err(ParseError::NegativeMaxMegas);
        }
        r.limits[0] = mega_limit(m);
    }
    let pool_err = |field, index| {
        move |error| ParseError::Pool {
            field,
            index,
            error,
        }
    };
    for (i, f) in t.factions.unwrap_or_default().into_iter().enumerate() {
        let pool = prepare(f.name, f.pool).map_err(pool_err(PoolField::Factions, i))?;
        r.factions.push(pool);
    }
    for (i, l) in t.limits.unwrap_or_default().into_iter().enumerate() {
        let pool = prepare(l.name, l.pool).map_err(pool_err(PoolField::Limits, i))?;
        if pool.name == LIMIT_MEGA || pool.name == LIMIT_RESTRICTED {
            return Err(ParseError::ReservedLimitName {
                index: i,
                name: pool.name,
            });
        }
        let min = l.min.unwrap_or(0);
        let max = l.max.filter(|&m| m >= 0);
        if min < 0 || max.is_some_and(|m| min > m) {
            return Err(ParseError::LimitRange { index: i });
        }
        r.limits.push(Limit { pool, min, max });
    }
    for (i, s) in slots.into_iter().enumerate() {
        let pool = prepare(s.name, s.pool).map_err(pool_err(PoolField::Slots, i))?;
        r.slots.push(pool);
    }
    if let Some(p) = t.points {
        let (budget, floor) = (p.budget.unwrap_or(0.0), p.floor.unwrap_or(0.0));
        if budget <= 0.0 || floor < 0.0 || budget.is_infinite() {
            return Err(ParseError::PointsBudget);
        }
        let mut costs = Vec::new();
        for (i, c) in p.costs.unwrap_or_default().into_iter().enumerate() {
            let pool = prepare(None, c.pool).map_err(pool_err(PoolField::Costs, i))?;
            let points = c.points.unwrap_or(0.0);
            if points < 0.0 {
                return Err(ParseError::NegativeCost { index: i });
            }
            costs.push(Cost { points, pool });
        }
        r.points = Some(Points {
            budget,
            floor,
            costs,
        });
    }
    Ok(())
}

/// A pool from its JSON filters.
fn prepare(name: Option<String>, filters: Option<Vec<FilterJson>>) -> Result<Pool, PoolError> {
    let filters = filters.unwrap_or_default();
    if filters.is_empty() {
        return Err(PoolError::NoFilter);
    }
    let mut out = Vec::with_capacity(filters.len());
    for (i, f) in filters.into_iter().enumerate() {
        let found = f.filter_type.unwrap_or_default();
        let kind = match found.as_str() {
            "type" => FilterKind::Type,
            "tag" => FilterKind::Tag,
            "id" => FilterKind::Id,
            "dex" => FilterKind::Dex,
            _ => return Err(PoolError::FilterType { filter: i, found }),
        };
        let values = f.values.unwrap_or_default();
        let mut filter = Filter {
            kind,
            text: Vec::with_capacity(values.len()),
            nums: Vec::new(),
        };
        for v in &values {
            match v {
                Value::String(s) => {
                    filter.text.push(s.to_lowercase());
                    if let Ok(x) = s.parse::<f64>() {
                        filter.nums.push(x);
                    }
                }
                Value::Number(n) => {
                    let x = n.as_f64().ok_or(PoolError::Value { filter: i })?;
                    filter.text.push(x.to_string());
                    filter.nums.push(x);
                }
                _ => return Err(PoolError::Value { filter: i }),
            }
        }
        let n = filter.nums.len();
        if kind == FilterKind::Dex && (n == 0 || !n.is_multiple_of(2) || n != values.len()) {
            return Err(PoolError::DexPairs { filter: i });
        }
        out.push(filter);
    }
    Ok(Pool {
        name: name.unwrap_or_default(),
        filters: out,
    })
}
