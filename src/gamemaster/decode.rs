//! The file shapes of the entries that need a conversion after the serde decode (`types.rs` has the decoded
//! types). Each conversion checks the shapes the engine relies on and gives an error for anything else.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};

use super::types::{
    BuffTarget, DamageMethod, Family, FilterType, FormChange, MoveBuffs, MoveCategory, MoveData,
    OverrideEntry, PokemonData, Stats,
};
use crate::damage::Type;

/// A boolean option that the data writes as true/false or as a number (`excludeLowPokemon: 1`).
pub(super) fn flag<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flag {
        Bool(bool),
        Number(f64),
    }
    Ok(match Flag::deserialize(d)? {
        Flag::Bool(b) => b,
        Flag::Number(n) => n != 0.0,
    })
}

/// A move id that a file gives as a string or as a one-element array of strings.
#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum MoveIdValue {
    One(String),
    Array([String; 1]),
}

impl MoveIdValue {
    pub(crate) fn is_array(&self) -> bool {
        matches!(self, MoveIdValue::Array(_))
    }

    pub(crate) fn into_id(self) -> String {
        match self {
            MoveIdValue::One(s) => s,
            MoveIdValue::Array([s]) => s,
        }
    }
}

/// A list of move ids, each a string or a one-element array (a ranking entry's `moveset`).
pub(super) fn move_id_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let values = Vec::<MoveIdValue>::deserialize(d)?;
    Ok(values.into_iter().map(MoveIdValue::into_id).collect())
}

/// `thirdMoveCost`: a stardust cost, or false for a Pokemon that cannot learn a third move.
#[derive(Deserialize)]
#[serde(untagged)]
enum ThirdMoveCost {
    Cost(i32),
    No(bool),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PokemonJson {
    #[serde(default)]
    dex: i32,
    species_id: String,
    species_name: String,
    alias_id: Option<String>,
    original_form_id: Option<String>,
    #[serde(default)]
    base_stats: Stats,
    types: [Type; 2],
    #[serde(default)]
    fast_moves: Vec<String>,
    #[serde(default)]
    charged_moves: Vec<String>,
    #[serde(default)]
    extra_charged_moves: Vec<String>,
    #[serde(default)]
    legacy_moves: Vec<String>,
    #[serde(default)]
    elite_moves: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    nicknames: Vec<String>,
    /// [level, atk, def, hp].
    #[serde(rename = "defaultIVs", default)]
    default_ivs: BTreeMap<String, [f64; 4]>,
    #[serde(rename = "level25CP")]
    level25_cp: Option<i32>,
    level_cap: Option<f64>,
    level_floor: Option<f64>,
    #[serde(default)]
    buddy_distance: i32,
    third_move_cost: Option<ThirdMoveCost>,
    #[serde(default, deserialize_with = "flag")]
    released: bool,
    family: Option<Family>,
    form_change: Option<FormChange>,
    #[serde(default)]
    native_stat_buffs: [i32; 2],
}

impl TryFrom<PokemonJson> for PokemonData {
    type Error = String;

    fn try_from(r: PokemonJson) -> Result<Self, String> {
        let third_move_cost = match r.third_move_cost {
            None | Some(ThirdMoveCost::No(false)) => None,
            Some(ThirdMoveCost::Cost(c)) => Some(c),
            Some(ThirdMoveCost::No(true)) => {
                return Err(format!(
                    "pokemon {:?}: thirdMoveCost true is not a cost",
                    r.species_id
                ));
            }
        };
        let default_ivs = r
            .default_ivs
            .into_iter()
            .map(|(k, [level, atk, def, hp])| {
                // The IVs are whole numbers in the file; `as` truncates toward zero.
                (
                    k,
                    super::types::DefaultIv {
                        level,
                        atk: atk as i32,
                        def: def as i32,
                        hp: hp as i32,
                    },
                )
            })
            .collect();
        Ok(PokemonData {
            dex: r.dex,
            species_id: r.species_id,
            species_name: r.species_name,
            alias_id: r.alias_id,
            original_form_id: r.original_form_id,
            base_stats: r.base_stats,
            types: r.types,
            fast_moves: r.fast_moves,
            charged_moves: r.charged_moves,
            extra_charged_moves: r.extra_charged_moves,
            legacy_moves: r.legacy_moves,
            elite_moves: r.elite_moves,
            tags: r.tags,
            nicknames: r.nicknames,
            default_ivs,
            level25_cp: r.level25_cp,
            level_cap: r.level_cap,
            level_floor: r.level_floor,
            buddy_distance: r.buddy_distance,
            third_move_cost,
            released: r.released,
            family: r.family,
            form_change: r.form_change,
            native_stat_buffs: r.native_stat_buffs,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MoveJson {
    move_id: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "type")]
    move_type: Type,
    abbreviation: Option<String>,
    archetype: Option<String>,
    category: Option<MoveCategory>,
    damage_method: Option<DamageMethod>,
    #[serde(default)]
    power: i32,
    #[serde(default)]
    energy: i32,
    #[serde(default)]
    energy_gain: i32,
    #[serde(default)]
    cooldown: i32,
    #[serde(default)]
    turns: i32,
    buffs: Option<[i32; 2]>,
    #[serde(default)]
    buffs_self: [i32; 2],
    #[serde(default)]
    buffs_opponent: [i32; 2],
    buff_target: Option<BuffTarget>,
    /// A decimal string (".4").
    buff_apply_chance: Option<String>,
    #[serde(default, deserialize_with = "flag")]
    is_mega_move: bool,
    #[serde(default, deserialize_with = "flag")]
    unlisted: bool,
    #[serde(default)]
    tags: Vec<String>,
}

impl TryFrom<MoveJson> for MoveData {
    type Error = String;

    fn try_from(r: MoveJson) -> Result<Self, String> {
        // A move without buffs ignores buffTarget and buffApplyChance.
        let buffs = match r.buffs {
            None => None,
            Some(buffs) => {
                let target = r
                    .buff_target
                    .ok_or_else(|| format!("move {}: buffs without buffTarget", r.move_id))?;
                let chance = r.buff_apply_chance.as_deref().unwrap_or_default();
                let apply_chance = chance
                    .parse::<f64>()
                    .map_err(|e| format!("move {}: buffApplyChance {chance:?}: {e}", r.move_id))?;
                Some(MoveBuffs {
                    buffs,
                    buffs_self: r.buffs_self,
                    buffs_opponent: r.buffs_opponent,
                    target,
                    apply_chance,
                })
            }
        };
        Ok(MoveData {
            move_id: r.move_id,
            name: r.name,
            move_type: r.move_type,
            abbreviation: r.abbreviation,
            archetype: r.archetype,
            category: r.category,
            damage_method: r.damage_method,
            power: r.power,
            energy: r.energy,
            energy_gain: r.energy_gain,
            cooldown: r.cooldown,
            turns: r.turns,
            buffs,
            is_mega_move: r.is_mega_move,
            unlisted: r.unlisted,
            tags: r.tags,
        })
    }
}

/// A filter value: a string or a number.
#[derive(Deserialize)]
#[serde(untagged)]
enum FilterValue {
    String(String),
    Number(f64),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FilterJson {
    filter_type: FilterType,
    #[serde(default)]
    values: Vec<FilterValue>,
    #[serde(default)]
    leagues: Vec<i32>,
    #[serde(default, deserialize_with = "flag")]
    include_shadows: bool,
}

impl From<FilterJson> for super::types::Filter {
    fn from(r: FilterJson) -> Self {
        let mut values = Vec::new();
        let mut numbers = Vec::new();
        for v in r.values {
            match v {
                // PvPoke compares a dex value as a number, also when it is text. Other text keeps its place in
                // the pairs and matches nothing.
                FilterValue::String(s) if r.filter_type == FilterType::Dex => {
                    numbers.push(s.trim().parse().unwrap_or(f64::NAN));
                }
                FilterValue::String(s) => values.push(s),
                FilterValue::Number(n) => numbers.push(n),
            }
        }
        super::types::Filter {
            filter_type: r.filter_type,
            values,
            numbers,
            leagues: r.leagues,
            include_shadows: r.include_shadows,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OverrideJson {
    species_id: String,
    fast_move: Option<MoveIdValue>,
    charged_moves: Option<Vec<String>>,
    #[serde(default)]
    extra_charged_moves: Vec<String>,
    weight: Option<f64>,
    editor_score: Option<f64>,
    editor_notes: Option<String>,
}

impl From<OverrideJson> for OverrideEntry {
    fn from(r: OverrideJson) -> Self {
        let fast_move_array = r.fast_move.as_ref().is_some_and(MoveIdValue::is_array);
        // An empty fast move id is no forced fast move.
        let fast_move = r
            .fast_move
            .map(MoveIdValue::into_id)
            .filter(|id| !id.is_empty());
        OverrideEntry {
            species_id: r.species_id,
            fast_move_array: fast_move_array && fast_move.is_some(),
            fast_move,
            charged_moves: r.charged_moves,
            extra_charged_moves: r.extra_charged_moves,
            weight: r.weight,
            editor_score: r.editor_score,
            editor_notes: r.editor_notes,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GroupJson {
    species_id: String,
    fast_move: Option<String>,
    /// One file writes the fast move under "fastMoves".
    fast_moves: Option<String>,
    #[serde(default)]
    charged_moves: Vec<String>,
    weight: Option<f64>,
    shadow_type: Option<String>,
    level: Option<f64>,
    ivs: Option<Vec<f64>>,
}

impl From<GroupJson> for super::types::GroupEntry {
    fn from(r: GroupJson) -> Self {
        super::types::GroupEntry {
            species_id: r.species_id,
            fast_move: r
                .fast_move
                .filter(|f| !f.is_empty())
                .or(r.fast_moves)
                .unwrap_or_default(),
            charged_moves: r.charged_moves,
            weight: r.weight,
            shadow_type: r.shadow_type,
            level: r.level,
            ivs: r.ivs,
        }
    }
}
