//! The actions of a battle: what an action does and its state.

/// The Gulp Missile that Cramorant fires from its gulping or gorging form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gulp {
    Arrokuda,
    Pikachu,
}

impl Gulp {
    /// The id of the move in Cramorant's extra charged move pool.
    pub fn move_id(self) -> &'static str {
        match self {
            Gulp::Arrokuda => "GULP_MISSILE_ARROKUDA",
            Gulp::Pikachu => "GULP_MISSILE_PIKACHU",
        }
    }
}

/// The move of a charged action, found when the action resolves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargedMove {
    /// The move in a charged slot (none for an empty slot).
    Slot(usize),
    /// The Gulp Missile in the extra charged move pool (none when the pool does not have it).
    Gulp(Gulp),
}

/// What an action does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    /// The fast move the Pokemon has when the action resolves.
    Fast,
    Charged(ChargedMove),
    /// A switch to the team member at this team index (real-time battles only).
    Switch(usize),
}

/// One action of a Pokemon. `actor` is the Pokemon's `index` (its slot; 1 for both sides of a mirror cell).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub kind: ActionKind,
    pub actor: usize,
    pub turn: i32,
    pub priority: i32,
    pub valid: bool,
    pub processed: bool,
}
