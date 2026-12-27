//! The damage constants, the type chart, the type effectiveness and the damage formulas.

mod constants;
mod effectiveness;
mod formula;
mod types;

pub use constants::*;
pub use effectiveness::{effectiveness, effectiveness_table};
pub use formula::{by_stats, charge_multiplier, default, mega_multiplier, percent_max_hp};
pub use types::{NUM_TYPES, TYPE_NAMES, Type};
