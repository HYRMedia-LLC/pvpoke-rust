//! The game data model: the decoded entries of gamemaster.json and of the override, group and ranking files.
//! A plain serde decode with the field names of the files (`decode.rs` has the shapes that need a conversion).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use super::decode::{flag, move_id_list};
use crate::damage::Type;

/// `data.settings`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub max_buff_stages: i32,
    pub buff_divisor: f64,
}

/// One ranking scenario. `shields[0]` and `energy[0]` apply to the ranked Pokemon, `[1]` to the opponent;
/// `energy` is the number of fast moves of energy the side starts with.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Scenario {
    pub slug: String,
    pub shields: [i32; 2],
    pub energy: [i32; 2],
}

/// A stat block: base stats or effective stats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub atk: f64,
    pub def: f64,
    pub hp: f64,
}

/// A Pokemon's evolution family entry.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Family {
    pub id: String,
    pub parent: Option<String>,
    #[serde(default)]
    pub evolutions: Vec<String>,
}

/// The kind of a form change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormChangeType {
    Set,
    Toggle,
}

/// When a form change happens. A trigger that the engine does not know never fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// The form that starts each battle.
    BattleStart,
    /// The HP fall below `amount` of the maximum HP.
    Hp,
    ActivateShield,
    ActivateCharged,
    ChargedMove,
    ChargedMoveDamage,
    /// The form does not change again (Mimikyu in Busted Form).
    None,
    #[serde(other)]
    Other,
}

/// The effect of a form change. An effect that the engine does not know has no effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormChangeEffect {
    Protect,
    #[serde(other)]
    Other,
}

/// The `formChange` block of a Pokemon (Aegislash, Mimikyu, Cramorant, Morpeko, Minior). `animation_time` is
/// the pause of the form change animation (ms, PvPoke's `formChange.animationTime`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormChange {
    #[serde(rename = "type")]
    pub change_type: FormChangeType,
    pub trigger: Trigger,
    pub effect: Option<FormChangeEffect>,
    pub move_id: Option<String>,
    #[serde(rename = "moveIDs", default)]
    pub move_ids: Vec<String>,
    pub alternative_form_id: Option<String>,
    pub default_form_id: Option<String>,
    #[serde(default)]
    pub reset_on_switch: bool,
    pub amount: Option<f64>,
    #[serde(default)]
    pub animation_time: i32,
}

/// A default IV spread of a league: the level and the attack, defense and HP IVs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DefaultIv {
    pub level: f64,
    pub atk: i32,
    pub def: i32,
    pub hp: i32,
}

/// One gamemaster Pokemon entry.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "super::decode::PokemonJson")]
pub struct PokemonData {
    pub dex: i32,
    pub species_id: String,
    pub species_name: String,
    pub alias_id: Option<String>,
    pub original_form_id: Option<String>,
    pub base_stats: Stats,
    /// The second type is `Type::None` for a single-type Pokemon.
    pub types: [Type; 2],
    pub fast_moves: Vec<String>,
    pub charged_moves: Vec<String>,
    pub extra_charged_moves: Vec<String>,
    pub legacy_moves: Vec<String>,
    pub elite_moves: Vec<String>,
    pub tags: Vec<String>,
    pub nicknames: Vec<String>,
    /// Keyed "cp1500", "cp1500l40", ...
    pub default_ivs: BTreeMap<String, DefaultIv>,
    pub level25_cp: Option<i32>,
    pub level_cap: Option<f64>,
    pub level_floor: Option<f64>,
    pub buddy_distance: i32,
    /// `None` when the Pokemon cannot learn a third move (the file writes `false`).
    pub third_move_cost: Option<i32>,
    pub released: bool,
    pub family: Option<Family>,
    pub form_change: Option<FormChange>,
    /// Attack and defense stages.
    pub native_stat_buffs: [i32; 2],
}

impl PokemonData {
    /// Whether the entry has the tag.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }

    /// Whether the species has a third charged move slot (a Mega Evolution).
    pub fn has_third_charged_move(&self) -> bool {
        self.has_tag("mega")
    }

    /// 0 without a family, 1 for a species that evolves and has no parent, 2 for one that evolves and has a
    /// parent, 3 for a final form with a parent.
    pub fn evolution_stage(&self) -> i32 {
        let Some(f) = &self.family else { return 0 };
        match (!f.evolutions.is_empty(), f.parent.is_some()) {
            (true, false) => 1,
            (true, true) => 2,
            (false, true) => 3,
            (false, false) => 0,
        }
    }
}

/// Whether a move is a fast move or a charged move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveCategory {
    Fast,
    Charged,
}

/// How a move's damage is computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum DamageMethod {
    /// `damage::default`.
    #[serde(rename = "default")]
    Default,
    /// `damage::percent_max_hp`.
    #[serde(rename = "percentMaxHP")]
    PercentMaxHp,
}

/// Who a move's stat changes apply to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuffTarget {
    /// The user of the move ("self").
    #[serde(rename = "self")]
    User,
    Opponent,
    /// `buffs_self` to the user, `buffs_opponent` to the opponent.
    Both,
}

/// The stat changes of a move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveBuffs {
    /// Attack and defense stages.
    pub buffs: [i32; 2],
    pub buffs_self: [i32; 2],
    pub buffs_opponent: [i32; 2],
    pub target: BuffTarget,
    pub apply_chance: f64,
}

/// One gamemaster move entry.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "super::decode::MoveJson")]
pub struct MoveData {
    pub move_id: String,
    pub name: String,
    pub move_type: Type,
    pub abbreviation: Option<String>,
    pub archetype: Option<String>,
    pub category: Option<MoveCategory>,
    pub damage_method: Option<DamageMethod>,
    pub power: i32,
    pub energy: i32,
    pub energy_gain: i32,
    pub cooldown: i32,
    pub turns: i32,
    pub buffs: Option<MoveBuffs>,
    pub is_mega_move: bool,
    pub unlisted: bool,
    pub tags: Vec<String>,
}

/// The kind of a cup filter. A filter of a kind that the engine does not know never matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FilterType {
    Type,
    Dex,
    Tag,
    Cost,
    Distance,
    Evolution,
    Id,
    Move,
    MoveType,
    #[serde(other)]
    Other,
}

/// One cup include or exclude filter. `values` holds the string values (types, tags, ids, moves) and
/// `numbers` the number values (dex ranges, evolution stages, costs, distances), each in file order.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(from = "super::decode::FilterJson")]
pub struct Filter {
    pub filter_type: FilterType,
    pub values: Vec<String>,
    pub numbers: Vec<f64>,
    /// The leagues (CP) where the filter applies; empty = every league.
    pub leagues: Vec<i32>,
    pub include_shadows: bool,
}

/// One gamemaster cup, or a custom cup object.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cup {
    pub name: String,
    pub ranking_alias: Option<String>,
    pub include: Vec<Filter>,
    pub exclude: Vec<Filter>,
    /// `None` = the default level cap.
    pub level_cap: Option<f64>,
    #[serde(deserialize_with = "flag")]
    pub exclude_low_pokemon: bool,
    #[serde(deserialize_with = "flag")]
    pub filter_targets: bool,
    #[serde(deserialize_with = "flag")]
    pub include_low_stat_product: bool,
    /// The team rules of the cup as JSON. The rankings do not read them.
    pub team_rules: Option<Value>,
    pub tier_rules: Option<Value>,
    pub restricted_pokemon: Option<Value>,
    pub restricted_picks: Option<Value>,
    pub slots: Option<Value>,
}

/// One gamemaster format: a cup at a CP and its meta group.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Format {
    pub title: String,
    pub cup: String,
    pub cp: i32,
    pub meta: String,
}

/// One entry of `overrides/<cup>/<cp>.json`. Duplicate species ids are common; `OverrideSet::find` returns
/// the first.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(from = "super::decode::OverrideJson")]
pub struct OverrideEntry {
    pub species_id: String,
    /// The forced fast move.
    pub fast_move: Option<String>,
    /// The file gives the fast move as a one-element array; the ranking output repeats that form.
    pub fast_move_array: bool,
    /// `None` = no forced charged moves; empty = no forced moves, slot 1 cleared.
    pub charged_moves: Option<Vec<String>>,
    pub extra_charged_moves: Vec<String>,
    pub weight: Option<f64>,
    pub editor_score: Option<f64>,
    pub editor_notes: Option<String>,
}

/// The override file of one cup and league.
#[derive(Clone, Debug, PartialEq)]
pub struct OverrideSet {
    pub league: i32,
    pub cup: String,
    pub pokemon: Vec<OverrideEntry>,
}

impl OverrideSet {
    /// The first entry of the species.
    pub fn find(&self, species_id: &str) -> Option<&OverrideEntry> {
        self.pokemon.iter().find(|e| e.species_id == species_id)
    }
}

/// One entry of `groups/<group>.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(from = "super::decode::GroupJson")]
pub struct GroupEntry {
    pub species_id: String,
    pub fast_move: String,
    pub charged_moves: Vec<String>,
    pub weight: Option<f64>,
    pub shadow_type: Option<String>,
    pub level: Option<f64>,
    pub ivs: Option<Vec<f64>>,
}

/// One `{moveId, uses}` item of a ranking entry. The files write null uses for moves whose usage has no value
/// (Cramorant, Aegislash shield, ...).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveUse {
    pub move_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uses: Option<f64>,
}

/// The `moves` object of a ranking entry.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MoveUsageBlock {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fast_moves: Vec<MoveUse>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub charged_moves: Vec<MoveUse>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra_charged_moves: Vec<MoveUse>,
}

/// The input side of a `rankings-<cp>.json` entry. A moveset value can be a one-element array (an override
/// fast move written as given).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RankingEntry {
    pub species_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub species_name: String,
    #[serde(default, serialize_with = "js_number")]
    pub score: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scores: Vec<f64>,
    #[serde(default, deserialize_with = "move_id_list")]
    pub moveset: Vec<String>,
    #[serde(default)]
    pub moves: MoveUsageBlock,
}

impl RankingEntry {
    /// Keeps only what a ranking run reads: the score, the moveset and the ids of the moves that the Pokemon gets.
    /// `ranker::encode` writes the trimmed entries as a smaller ranking file for `rankings`.
    pub fn trim(&mut self) {
        self.species_name.clear();
        self.scores.clear();
        let m = &mut self.moves;
        for (list, kept) in [
            (&mut m.fast_moves, 1),
            (&mut m.charged_moves, 2),
            (&mut m.extra_charged_moves, 1),
        ] {
            list.truncate(kept);
            for u in list {
                u.uses = None;
            }
        }
    }
}

/// A number as JSON.stringify writes it: a whole number has no decimal point.
fn js_number<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    let whole = *n as i64;
    if whole as f64 == *n {
        s.serialize_i64(whole)
    } else {
        s.serialize_f64(*n)
    }
}

/// The derived, immutable form of a gamemaster move (`build_move_template`); a battle copies it into its own
/// mutable move.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveTemplate {
    pub move_id: String,
    pub name: String,
    pub move_type: Type,
    pub category: MoveCategory,
    pub damage_method: DamageMethod,
    pub abbreviation: String,
    pub archetype: Option<String>,
    pub power: i32,
    pub energy: i32,
    pub energy_gain: i32,
    pub cooldown: i32,
    pub turns: i32,
    pub buffs: [i32; 2],
    pub buffs_self: [i32; 2],
    pub buffs_opponent: [i32; 2],
    /// `None` = no buffs.
    pub buff_target: Option<BuffTarget>,
    pub buff_apply_chance: f64,
    pub self_debuffing: bool,
    pub self_buffing: bool,
    pub self_attack_debuffing: bool,
    pub self_defense_debuffing: bool,
    pub legacy: bool,
    pub is_mega_move: bool,
    pub tags: Vec<String>,
}

impl MoveTemplate {
    /// Whether the move changes stat stages.
    pub fn has_buffs(&self) -> bool {
        self.buff_target.is_some()
    }

    /// Whether the move has the tag.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }
}
