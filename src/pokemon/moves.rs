//! The moves of a Pokemon: each Pokemon owns its `Move` values and names them by `MoveId`.

use crate::damage::Type;
use crate::gamemaster::{self, DamageMethod, MoveCategory, MoveTemplate};

/// The index of a move in `Pokemon::moves`. A pool or a slot holds ids; two ids are the same move only when
/// they are equal (a copy of a move made by a selection has its own id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MoveId(pub(crate) u16);

impl MoveId {
    /// The index in `Pokemon::moves`.
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// Who the stat changes of a move apply to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffTarget {
    /// The user of the move.
    User,
    Opponent,
    /// `buffs_self` to the user, `buffs_opponent` to the opponent.
    Both,
    /// A move that `reset_moves` marks as self-debuffing (Aegislash in Shield Form): no stat changes apply.
    Marked,
}

impl From<gamemaster::BuffTarget> for BuffTarget {
    fn from(t: gamemaster::BuffTarget) -> Self {
        match t {
            gamemaster::BuffTarget::User => BuffTarget::User,
            gamemaster::BuffTarget::Opponent => BuffTarget::Opponent,
            gamemaster::BuffTarget::Both => BuffTarget::Both,
        }
    }
}

/// The move tags that the engine reads, as bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveTags(u8);

impl MoveTags {
    pub const INSTANT: MoveTags = MoveTags(1);
    pub const IGNORES_FAINT: MoveTags = MoveTags(2);
    pub const UNEDITABLE: MoveTags = MoveTags(4);
    pub const UNLISTED: MoveTags = MoveTags(8);

    fn parse(tags: &[String]) -> MoveTags {
        let bits = tags.iter().fold(0, |b, s| {
            b | match s.as_str() {
                "instant" => 1,
                "ignoresFaint" => 2,
                "uneditable" => 4,
                "unlisted" => 8,
                _ => 0,
            }
        });
        MoveTags(bits)
    }

    /// The bits.
    pub fn bits(self) -> u8 {
        self.0
    }

    /// Whether every bit of `tag` is set.
    pub fn has(self, tag: MoveTags) -> bool {
        self.0 & tag.0 == tag.0
    }
}

/// The usage of a move before the shares (`usage.rs`): a value, or free (a charged move without energy that
/// deals damage: it outweighs every move with a value), or no value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum RawUsage {
    #[default]
    None,
    Free,
    Value(f64),
}

/// One move of one Pokemon: the gamemaster template, the stat changes (which `reset_moves` can change) and the
/// values for the current opponent.
#[derive(Clone, Debug)]
pub struct Move<'gm> {
    pub template: &'gm MoveTemplate,
    /// The type of the template, or the type that the species gives the move (Multi-Attack).
    pub(super) move_type: Type,
    /// A charged move (else a fast move).
    pub charged: bool,
    /// Deals a percentage of the defender's maximum HP.
    pub percent_max_hp: bool,
    /// Attack and defense stages.
    pub buffs: [i32; 2],
    pub buffs_self: [i32; 2],
    pub buffs_opponent: [i32; 2],
    /// `None` = no stat changes.
    pub buff_target: Option<BuffTarget>,
    /// The chance that the stat changes apply; `None` for a move without gamemaster stat changes (also when
    /// `reset_moves` gives it self-debuffing stat changes, so its usage has no value).
    pub buff_apply_chance: Option<f64>,
    pub self_debuffing: bool,
    pub self_buffing: bool,
    pub self_attack_debuffing: bool,
    pub self_defense_debuffing: bool,
    pub legacy: bool,
    pub elite: bool,
    pub is_custom: bool,
    pub tags: MoveTags,

    // The values for the current opponent (initialize_move, reset_moves, the move usage, the battle).
    pub stab: f64,
    pub damage: i32,
    pub dps: f64,
    pub dpe: f64,
    pub eps: f64,
    pub deps: f64,
    pub(crate) usage: RawUsage,
    /// The powers of the move usage that read only the template (`usage::template_powers`).
    pub(crate) energy_pow4: f64,
    pub(crate) gain_pow4: f64,
    /// The chance buffs apply by a deterministic meter.
    pub uses_buff_meter: bool,
    pub buff_apply_meter: f64,
}

impl<'gm> Move<'gm> {
    /// `NewMove`: a new move of a template.
    pub fn new(t: &'gm MoveTemplate) -> Move<'gm> {
        let (energy_pow4, gain_pow4) = super::usage::template_powers(t);
        Move {
            template: t,
            move_type: t.move_type,
            charged: t.category == MoveCategory::Charged,
            percent_max_hp: t.damage_method == DamageMethod::PercentMaxHp,
            buffs: t.buffs,
            buffs_self: t.buffs_self,
            buffs_opponent: t.buffs_opponent,
            buff_target: t.buff_target.map(BuffTarget::from),
            buff_apply_chance: t.has_buffs().then_some(t.buff_apply_chance),
            self_debuffing: t.self_debuffing,
            self_buffing: t.self_buffing,
            self_attack_debuffing: t.self_attack_debuffing,
            self_defense_debuffing: t.self_defense_debuffing,
            legacy: t.legacy,
            elite: false,
            is_custom: false,
            tags: MoveTags::parse(&t.tags),
            stab: 0.0,
            damage: 0,
            dps: 0.0,
            dpe: 0.0,
            eps: 0.0,
            deps: 0.0,
            usage: RawUsage::None,
            energy_pow4,
            gain_pow4,
            uses_buff_meter: false,
            buff_apply_meter: 0.0,
        }
    }

    pub fn id(&self) -> &'gm str {
        &self.template.move_id
    }

    pub fn name(&self) -> &'gm str {
        &self.template.name
    }

    pub fn move_type(&self) -> Type {
        self.move_type
    }

    pub fn power(&self) -> i32 {
        self.template.power
    }

    pub fn energy(&self) -> i32 {
        self.template.energy
    }

    pub fn energy_gain(&self) -> i32 {
        self.template.energy_gain
    }

    /// Milliseconds.
    pub fn cooldown(&self) -> i32 {
        self.template.cooldown
    }

    pub fn turns(&self) -> i32 {
        self.template.turns
    }

    pub fn is_mega_move(&self) -> bool {
        self.template.is_mega_move
    }

    /// Whether the move has stat changes.
    pub fn has_buffs(&self) -> bool {
        self.buff_target.is_some()
    }

    /// Whether the stat changes always apply (a chance of 1).
    pub fn certain_buffs(&self) -> bool {
        self.buff_apply_chance == Some(1.0)
    }

    /// `markSelfDebuffing`: empty self-debuffing stat changes. A move that had no stat changes has no buff
    /// chance, so its usage has no value.
    pub(crate) fn mark_self_debuffing(&mut self, target: BuffTarget) {
        self.buffs = [0, 0];
        self.buff_target = Some(target);
        self.self_debuffing = true;
    }
}

/// Whether both moves have a buff chance and a's is higher.
pub(crate) fn higher_buff_chance(a: &Move, b: &Move) -> bool {
    matches!((a.buff_apply_chance, b.buff_apply_chance), (Some(x), Some(y)) if x > y)
}
