//! The names and limits that the game data and PvPoke's pages share.

use std::borrow::Cow;

use super::Cup;

/// The CP limits of the leagues. 10000 is the Master League, which has no limit.
pub const LEAGUES: [i32; 4] = [500, 1500, 2500, 10000];

/// The level caps that PvPoke's pages offer. 41 and 51 are the caps of a best buddy.
pub const LEVEL_CAPS: [i32; 4] = [40, 41, 50, 51];

/// The level cap of a battle and of a cup without one.
pub const DEFAULT_LEVEL_CAP: f64 = 50.0;

/// The cup name of a custom cup object (PvPoke's custom rankings page): the scoring runs 7 passes, and the low
/// performers leave the Pokemon list too.
pub const CUSTOM_CUP: &str = "custom";

/// The categories of the ranking files.
pub const RANKING_CATEGORIES: [&str; 7] = [
    "overall",
    "leads",
    "closers",
    "switches",
    "chargers",
    "attackers",
    "consistency",
];

/// The species id without its first Shadow part and its first XS part.
pub fn base_id(species_id: &str) -> Cow<'_, str> {
    let mut id = Cow::Borrowed(species_id);
    for part in ["_shadow", "_xs"] {
        if id.contains(part) {
            id = Cow::Owned(id.replacen(part, "", 1));
        }
    }
    id
}

/// The path of a ranking file in the data directory. `cup` is the name that `Cup::ranking_cup` gives.
pub fn ranking_path(cup: &str, category: &str, cp: i32) -> String {
    format!("rankings/{cup}/{category}/rankings-{cp}.json")
}

/// The path of the moveset overrides of a cup in the data directory.
pub fn override_path(cup: &str, cp: i32) -> String {
    format!("overrides/{cup}/{cp}.json")
}

impl Cup {
    /// The level cap that the cup sets for its battles. A cap of 0 is no cap.
    pub fn own_level_cap(&self) -> Option<f64> {
        self.level_cap.filter(|&l| l != 0.0)
    }

    /// The name of the cup whose ranking files this cup reads: its alias when it has one, else its own name.
    pub fn ranking_cup(&self) -> &str {
        self.ranking_alias
            .as_deref()
            .filter(|a| !a.is_empty())
            .unwrap_or(&self.name)
    }
}
