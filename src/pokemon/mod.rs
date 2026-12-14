//! Pokemon and their moves: species data, level, IVs, stats, move pools, move selection, form
//! changes, damage and move usage.
//!
//! A Pokemon is plain owned data. It borrows the gamemaster (`'gm`), owns its moves (`moves`, named by
//! `MoveId`) and holds no reference to a battle or to another Pokemon: the battle state that a function reads
//! is its `Arena` argument (the league and a `Defender` copy of the opponent). The battle owns both Pokemon.

mod consistency;
mod cpm;
mod damage;
mod forms;
mod ivs;
mod moves;
mod new;
mod reset;
mod select;
mod slots;
mod stats;
mod usage;

use std::borrow::Cow;
use std::fmt;

pub use cpm::{CPMS, NUM_CPMS, cpm_by_level, cpm_index, level_index};
pub use forms::FormStats;
pub use ivs::{IvCombination, IvOrder, IvStat};
pub use moves::{BuffTarget, Move, MoveId, MoveTags};
pub use new::legacy_moves;
pub use slots::{ActiveMoves, ChargedSlots};
pub(crate) use usage::AlignedUse;
pub use usage::{MoveUsage, MoveUse, sort_move_uses};

use crate::damage::{NUM_TYPES, Type};
use crate::gamemaster::{self, FormChange, GameMaster, MoveTemplate, PokemonData};

/// The effective stats of a Pokemon: attack and defense are real numbers, HP is whole.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub atk: f64,
    pub def: f64,
    pub hp: i32,
}

/// The individual values (0 to 15) of attack, defense and HP.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ivs {
    pub atk: i32,
    pub def: i32,
    pub hp: i32,
}

/// Normal, shadow or purified.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadowType {
    #[default]
    Normal,
    Shadow,
    Purified,
}

impl ShadowType {
    pub fn as_str(self) -> &'static str {
        match self {
            ShadowType::Normal => "normal",
            ShadowType::Shadow => "shadow",
            ShadowType::Purified => "purified",
        }
    }
}

/// A move slot: fast, charged or extra charged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveSlot {
    Fast,
    Charged,
    ExtraCharged,
}

/// The kind of move that made a Pokemon faint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaintSource {
    Fast,
    Charged,
}

/// What a defender gives to the damage of a move against it: the effective defense (stage and shadow
/// multipliers), the type effectiveness of each attack type, and the maximum HP (percent moves). A copy, so
/// the battle can give it for any opponent, the Pokemon itself included.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Defender {
    pub defense: f64,
    pub type_eff: [f64; NUM_TYPES],
    pub max_hp: i32,
}

impl Defender {
    /// The multiplier of an attack of type t (1 for `Type::None`).
    pub fn type_effectiveness(&self, t: Type) -> f64 {
        t.index().map_or(1.0, |i| self.type_eff[i])
    }
}

/// The opponent of a Pokemon in an arena.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Opponent {
    /// Another Pokemon: a copy of its values, which do not change while the function runs.
    Other(Defender),
    /// The Pokemon itself: a mirror cell of a battle, where both slots hold one Pokemon. A function reads its live values, so a reset or a form change sees its own changes.
    Itself,
}

/// The battle state that a Pokemon function reads: the league CP limit, the level cap,
/// and the opponent, when there is one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arena {
    pub cp: i32,
    pub level_cap: f64,
    pub opponent: Option<Opponent>,
}

impl Arena {
    /// The arena of a league without an opponent.
    pub fn new(cp: i32, level_cap: f64) -> Arena {
        Arena {
            cp,
            level_cap,
            opponent: None,
        }
    }

    /// This arena with the opponent.
    pub fn against(&self, opponent: Defender) -> Arena {
        Arena {
            opponent: Some(Opponent::Other(opponent)),
            ..*self
        }
    }

    /// This arena with the Pokemon as its own opponent (a mirror cell).
    pub fn against_itself(&self) -> Arena {
        Arena {
            opponent: Some(Opponent::Itself),
            ..*self
        }
    }
}

/// An error of a Pokemon function. The call stops where it fails, with the earlier changes kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// `new`: the species id is not in the gamemaster.
    UnknownSpecies(String),
    /// `new`: a move that the constructor adds (SPLASH, STRUGGLE, RETURN, FRUSTRATION) is not in the
    /// gamemaster.
    MissingMove(&'static str),
    /// A selection with no custom addition of an id that has no move.
    UnknownMove,
    /// A charged move selection needs the move of an empty charged slot.
    NilChargedSlot,
    /// A move without an energy cost in a charged slot.
    NoEnergyCost,
    /// A move without energy gain in the fast slot.
    NoEnergyGain,
    /// A charged slot index past the third slot.
    SlotIndex(usize),
    /// `change_form` to a form that is not in the gamemaster.
    UnknownForm,
    /// `change_form`: the new form has other base stats and no stats at this CP.
    NoFormStats,
    /// The move usage with empty charged move pools.
    NoChargedMoves,
    /// `auto_select_moves`: the move usage has no fast or no charged move.
    NoUsage,
    /// The move usage needs the YAWN move.
    NoYawn,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::UnknownSpecies(id) => write!(f, "pokemon: {id} not found"),
            Error::MissingMove(id) => write!(f, "pokemon: move {id} not found"),
            Error::UnknownMove => write!(f, "pokemon: select an unknown move id"),
            Error::NilChargedSlot => write!(f, "pokemon: empty charged move slot"),
            Error::NoEnergyCost => write!(
                f,
                "pokemon: a charged slot needs a move with an energy cost"
            ),
            Error::NoEnergyGain => {
                write!(f, "pokemon: the fast slot needs a move that gains energy")
            }
            Error::SlotIndex(i) => write!(f, "pokemon: charged slot {i} is past the third slot"),
            Error::UnknownForm => {
                write!(f, "pokemon: change to a form that is not in the gamemaster")
            }
            Error::NoFormStats => write!(f, "pokemon: no stats for the new form at this CP"),
            Error::NoChargedMoves => write!(f, "pokemon: move usage with empty charged move pools"),
            Error::NoUsage => write!(f, "pokemon: move usage without a fast or charged move"),
            Error::NoYawn => write!(f, "pokemon: move usage needs the YAWN move"),
        }
    }
}

impl std::error::Error for Error {}

/// One Pokemon: species data, level, IVs, stats, moves and battle state. A Pokemon is owned by one worker; the
/// gamemaster data it borrows is shared and read-only.
#[derive(Clone, Debug)]
pub struct Pokemon<'gm> {
    gm: &'gm GameMaster,
    /// The gamemaster entry of the species.
    pub data: &'gm PokemonData,
    /// The entries of the forms the Pokemon can change to (the species first), so a form change does not look
    /// an id up in the gamemaster index.
    forms: Vec<&'gm PokemonData>,

    pub species_id: String,
    pub alias_id: &'gm str,
    pub canonical_id: String,
    pub active_form_id: &'gm str,
    pub original_form_id: &'gm str,
    /// `None` resets a Pokemon with a form change into no form (`Error::UnknownForm`).
    pub start_form_id: Option<&'gm str>,
    pub species_name: Cow<'gm, str>,
    pub dex: i32,

    pub base_stats: gamemaster::Stats,
    pub stats: Stats,
    pub ivs: Ivs,
    pub types: [Type; 2],
    /// The effectiveness of each attack type against this Pokemon.
    pub type_eff: [f64; NUM_TYPES],

    pub level: f64,
    pub level_cap: f64,
    pub base_level_cap: f64,
    pub base_level_floor: f64,
    pub cpm: f64,
    pub mega_level: usize,
    pub cp: i32,

    pub hp: i32,
    pub start_hp: i32,
    pub energy: i32,
    pub start_energy: i32,
    /// Milliseconds.
    pub cooldown: i32,
    pub start_cooldown: i32,
    pub damage_window: i32,
    pub shields: i32,
    pub starting_shields: i32,
    /// Attack and defense stages.
    pub stat_buffs: [i32; 2],
    pub start_stat_buffs: [i32; 2],
    pub native_stat_buffs: [i32; 2],

    pub shadow_type: ShadowType,
    pub shadow_atk_mult: f64,
    pub shadow_def_mult: f64,
    pub shadow_eligible: bool,

    /// Every move of the Pokemon; the pools, the form moves and the slots name them by index.
    pub moves: Vec<Move<'gm>>,
    pub fast_move_pool: Vec<MoveId>,
    pub charged_move_pool: Vec<MoveId>,
    pub extra_charged_move_pool: Vec<MoveId>,
    /// The moves of the other form, kept out of the selectable pools.
    form_moves: Vec<MoveId>,
    pub fast_move: Option<MoveId>,
    /// The selected charged moves. A third slot (extra charged move) can leave an earlier slot empty.
    pub charged_moves: ChargedSlots,
    /// The selected charged moves, sorted for use.
    pub active_charged_moves: ActiveMoves,
    pub fastest_charged_move: Option<MoveId>,
    pub best_charged_move: Option<MoveId>,

    pub form_change: Option<&'gm FormChange>,

    /// The slot of the battle (0 or 1).
    pub index: usize,
    pub priority: i32,
    pub has_acted: bool,
    pub charged_moves_only: bool,
    pub farm_energy: bool,
    pub optimize_move_timing: bool,
    pub is_custom: bool,
    pub auto_level: bool,
    /// 0 never, 1 bait, 2 always bait.
    pub bait_shields: i32,
    pub faint_source: Option<FaintSource>,
    /// -1 until the battle logic sets it.
    pub turns_to_ko: f64,
    /// Shields used so far. The Training AI reads this count.
    pub shields_used: i32,
    /// The ranking weight of the Pokemon as an opponent (default 1).
    pub weight_modifier: f64,
    /// The overall ranking score of the recommended moveset (`select_recommended_moveset`; 0 until then).
    pub overall: f64,

    /// Cached bit flags for hot-loop species/form/tag checks (`FLAG_*`).
    pub(crate) special: u8,
    /// The fast-move baseline of the move usage.
    yawn: Option<&'gm MoveTemplate>,
    /// The work lists of the move usage.
    scratch_fast: Vec<MoveId>,
    scratch_charged: Vec<MoveId>,
}

impl<'gm> Pokemon<'gm> {
    /// The gamemaster the Pokemon was built from.
    pub fn gm(&self) -> &'gm GameMaster {
        self.gm
    }

    /// The move of an id.
    pub fn mv(&self, id: MoveId) -> &Move<'gm> {
        &self.moves[id.index()]
    }

    /// The move of an id, to change.
    pub fn mv_mut(&mut self, id: MoveId) -> &mut Move<'gm> {
        &mut self.moves[id.index()]
    }

    pub(crate) const FLAG_MEGA: u8 = 1 << 0;
    pub(crate) const FLAG_AEGISLASH_SHIELD: u8 = 1 << 1;
    pub(crate) const FLAG_CRAMORANT: u8 = 1 << 2;
    pub(crate) const FLAG_CRAMORANT_ACTIVE: u8 = 1 << 3;
    pub(crate) const FLAG_CRAMORANT_GULP: u8 = 1 << 4;
    pub(crate) const FLAG_MINIOR_METEOR: u8 = 1 << 5;
    pub(crate) const FLAG_MELMETAL: u8 = 1 << 6;
    pub(crate) const FLAG_CRESSELIA: u8 = 1 << 7;

    /// Recomputes `special` flags from `data`, `species_id`, `active_form_id` and `species_name`.
    pub(crate) fn refresh_special(&mut self) {
        let mut f = 0u8;
        if self.data.has_tag("mega") {
            f |= Self::FLAG_MEGA;
        }
        if self.active_form_id == "aegislash_shield" {
            f |= Self::FLAG_AEGISLASH_SHIELD;
        }
        if self.species_id == "cramorant" {
            f |= Self::FLAG_CRAMORANT;
        }
        if self.active_form_id == "cramorant" {
            f |= Self::FLAG_CRAMORANT_ACTIVE;
        }
        if matches!(
            self.active_form_id,
            "cramorant_gulping" | "cramorant_gorging"
        ) {
            f |= Self::FLAG_CRAMORANT_GULP;
        }
        if self.active_form_id == "minior_meteor" {
            f |= Self::FLAG_MINIOR_METEOR;
        }
        if self.species_name == "Melmetal" {
            f |= Self::FLAG_MELMETAL;
        }
        if self.species_name == "Cresselia" {
            f |= Self::FLAG_CRESSELIA;
        }
        self.special = f;
    }

    #[inline(always)]
    pub(crate) fn is_mega(&self) -> bool {
        self.special & Self::FLAG_MEGA != 0
    }

    #[inline(always)]
    pub(crate) fn is_aegislash_shield(&self) -> bool {
        self.special & Self::FLAG_AEGISLASH_SHIELD != 0
    }

    #[inline(always)]
    pub(crate) fn is_cramorant(&self) -> bool {
        self.special & Self::FLAG_CRAMORANT != 0
    }

    #[inline(always)]
    pub(crate) fn is_cramorant_active(&self) -> bool {
        self.special & Self::FLAG_CRAMORANT_ACTIVE != 0
    }

    #[inline(always)]
    pub(crate) fn is_cramorant_gulp(&self) -> bool {
        self.special & Self::FLAG_CRAMORANT_GULP != 0
    }

    #[inline(always)]
    pub(crate) fn is_minior_meteor(&self) -> bool {
        self.special & Self::FLAG_MINIOR_METEOR != 0
    }

    #[inline(always)]
    pub(crate) fn is_melmetal(&self) -> bool {
        self.special & Self::FLAG_MELMETAL != 0
    }

    #[inline(always)]
    pub(crate) fn is_cresselia(&self) -> bool {
        self.special & Self::FLAG_CRESSELIA != 0
    }

    /// The pool of a slot.
    pub(crate) fn pool(&self, slot: MoveSlot) -> &[MoveId] {
        match slot {
            MoveSlot::Fast => &self.fast_move_pool,
            MoveSlot::Charged => &self.charged_move_pool,
            MoveSlot::ExtraCharged => &self.extra_charged_move_pool,
        }
    }

    /// The first move with this id in a list.
    pub(crate) fn find_in(&self, list: &[MoveId], id: &str) -> Option<MoveId> {
        list.iter().copied().find(|&m| self.mv(m).id() == id)
    }

    /// Whether the Pokemon has the tag.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.data.has_tag(tag)
    }

    /// Whether the Pokemon can use an extra charged move (the "mega" tag).
    pub fn has_third_charged_move(&self) -> bool {
        self.has_tag("mega")
    }

    /// Whether the selected fast move or a selected charged move has this id. The pools are not searched.
    pub fn has_move(&self, id: &str) -> bool {
        self.fast_move.is_some_and(|m| self.mv(m).id() == id)
            || self
                .charged_moves
                .iter()
                .flatten()
                .any(|m| self.mv(m).id() == id)
    }

    /// Whether the move id (any case) is in one of the three pools.
    pub fn knows_move(&self, id: &str) -> bool {
        let id = id.to_uppercase();
        [
            &self.fast_move_pool,
            &self.charged_move_pool,
            &self.extra_charged_move_pool,
        ]
        .iter()
        .any(|pool| self.find_in(pool, &id).is_some())
    }

    /// Whether a fast pool move (not a Hidden Power) or a charged pool move has this type name. The extra
    /// charged pool is not searched.
    pub fn knows_move_type(&self, move_type: &str) -> bool {
        let fast = self.fast_move_pool.iter().map(|&m| self.mv(m));
        let charged = self.charged_move_pool.iter().map(|&m| self.mv(m));
        fast.filter(|m| !m.id().contains("HIDDEN_POWER"))
            .chain(charged)
            .any(|m| m.move_type().as_str() == move_type)
    }

    /// The stage of the Pokemon's family (`PokemonData::evolution_stage`).
    pub fn evolution_stage(&self) -> i32 {
        self.data.evolution_stage()
    }

    /// The last selected charged move that has stat changes with a chance of at least 0.5 and is not
    /// self-debuffing. The target is not checked, so certain opponent debuffs qualify.
    pub fn boost_move(&self) -> Option<MoveId> {
        self.charged_moves.iter().flatten().rfind(|&m| {
            let m = self.mv(m);
            m.has_buffs() && m.buff_apply_chance.is_some_and(|c| c >= 0.5) && !m.self_debuffing
        })
    }

    /// The defender copy of this Pokemon at its current stat stages.
    pub fn defender(&self) -> Defender {
        Defender {
            defense: self.effective_stat(1, false),
            type_eff: self.type_eff,
            max_hp: self.stats.hp,
        }
    }

    /// The defender values of the arena's opponent now: the copy, or this Pokemon's own for a mirror cell.
    pub(crate) fn opponent_defender(&self, arena: &Arena) -> Option<Defender> {
        match arena.opponent? {
            Opponent::Other(d) => Some(d),
            Opponent::Itself => Some(self.defender()),
        }
    }
}
