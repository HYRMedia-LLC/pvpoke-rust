//! Decode PvPoke game data and index species and moves.

mod decode;
mod files;
mod moves;
mod names;
mod types;

pub(crate) use decode::MoveIdValue;
pub use files::{group, overrides, rankings, strip_bom, trim_rankings};
pub use names::{
    CUSTOM_CUP, DEFAULT_LEVEL_CAP, LEAGUES, LEVEL_CAPS, RANKING_CATEGORIES, base_id, override_path,
    ranking_path,
};
pub use types::*;

use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::Deserialize;

use moves::build_move_template;

/// At most this many problems are kept in `Error::Invalid`.
const MAX_PROBLEMS: usize = 20;

/// An error of a game data decode.
#[derive(Debug)]
pub enum Error {
    /// The bytes are not the JSON shape of the file.
    Json(serde_json::Error),
    /// gamemaster.json has no settings.
    SettingsMissing,
    /// The invariants that the game master violates (at most `MAX_PROBLEMS`).
    Invalid(Vec<String>),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Json(e) => write!(f, "gamemaster: {e}"),
            Error::SettingsMissing => write!(f, "gamemaster: settings missing"),
            Error::Invalid(p) => write!(
                f,
                "gamemaster: {} invalid entries: {}",
                p.len(),
                p.join("; ")
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}

/// The site whose results the engine reproduces. The sites use the same method and differ in these rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rules {
    PvPoke,
    /// Meteor Form of Minior and Blade Form of Aegislash scale their stats by the battle form step of Pokemon GO
    /// (`pokemon::battle_form_step`). The EUIC duplicate of a species is in every cup, and the Great League duplicates
    /// are also in the Halloween Cup.
    PvPRank,
}

/// The decoded gamemaster.json: the Pokemon sorted by species name, the lookups built. It is immutable after
/// `parse` and safe to share between workers.
#[derive(Clone, Debug)]
pub struct GameMaster {
    /// Whose rankings the engine reproduces.
    pub rules: Rules,
    pub settings: Settings,
    /// leads, closers, switches, chargers, attackers.
    pub ranking_scenarios: Vec<Scenario>,
    /// File order.
    pub cups: Vec<Cup>,
    /// File order.
    pub formats: Vec<Format>,
    pub great_league_ineligible: Vec<String>,
    /// Sorted by species name (stable); this order drives every list built from it.
    pub pokemon: Vec<PokemonData>,
    /// File order.
    pub moves: Vec<MoveData>,
    /// The template of `moves[i]` at index i.
    move_templates: Vec<MoveTemplate>,
    pokemon_by_id: HashMap<String, usize>,
    move_by_id: HashMap<String, usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct GameMasterJson {
    settings: Option<Settings>,
    ranking_scenarios: Vec<Scenario>,
    cups: Vec<Cup>,
    formats: Vec<Format>,
    great_league_ineligible: Vec<String>,
    pokemon: Vec<PokemonData>,
    moves: Vec<MoveData>,
}

impl GameMaster {
    /// Decodes gamemaster.json bytes (a leading UTF-8 BOM is ignored): it sorts the Pokemon by species name,
    /// builds the lookups and the move templates.
    ///
    /// It checks the invariants and gives `Error::Invalid` with the violations: every Pokemon and move id is
    /// unique, every species id uses only `[a-z0-9_]` (the ranker's species order needs it), every move that gains
    /// energy has a positive cooldown (the battle divides by it), and every fast, charged and extra charged pool
    /// move exists in the moves.
    pub fn parse(b: &[u8], rules: Rules) -> Result<GameMaster, Error> {
        let raw: GameMasterJson = serde_json::from_slice(strip_bom(b))?;
        let settings = raw.settings.ok_or(Error::SettingsMissing)?;
        validate(&settings, &raw.ranking_scenarios, &raw.pokemon, &raw.moves)?;

        // PvPoke sorts the Pokemon by species name at load (the file is in dex order); everything that
        // iterates the Pokemon sees this order.
        let mut pokemon = raw.pokemon;
        pokemon.sort_by(|a, b| a.species_name.cmp(&b.species_name));

        let pokemon_by_id = pokemon
            .iter()
            .enumerate()
            .map(|(i, p)| (p.species_id.clone(), i))
            .collect();
        let move_by_id = raw
            .moves
            .iter()
            .enumerate()
            .map(|(i, m)| (m.move_id.clone(), i))
            .collect();
        let move_templates = raw.moves.iter().map(build_move_template).collect();
        Ok(GameMaster {
            rules,
            settings,
            ranking_scenarios: raw.ranking_scenarios,
            cups: raw.cups,
            formats: raw.formats,
            great_league_ineligible: raw.great_league_ineligible,
            pokemon,
            moves: raw.moves,
            move_templates,
            pokemon_by_id,
            move_by_id,
        })
    }

    /// The entry of a species id. The first "_xl" in `id` is ignored ("_xs" is not).
    pub fn pokemon_by_id(&self, id: &str) -> Option<&PokemonData> {
        let i = match id.contains("_xl") {
            true => self.pokemon_by_id.get(&id.replacen("_xl", "", 1)),
            false => self.pokemon_by_id.get(id),
        };
        i.map(|&i| &self.pokemon[i])
    }

    /// The gamemaster entry of a move id; "none" and unknown ids give `None`.
    pub fn move_data(&self, id: &str) -> Option<&MoveData> {
        self.move_index(id).map(|i| &self.moves[i])
    }

    /// The derived move of an id, built once at load; "none" and unknown ids give `None`.
    pub fn new_move(&self, id: &str) -> Option<&MoveTemplate> {
        self.move_index(id).map(|i| &self.move_templates[i])
    }

    fn move_index(&self, id: &str) -> Option<usize> {
        if id == "none" {
            return None;
        }
        self.move_by_id.get(id).copied()
    }

    /// The cup of that name (the last one when several share it).
    pub fn cup_by_name(&self, name: &str) -> Option<&Cup> {
        self.cups.iter().rev().find(|c| c.name == name)
    }
}

fn validate(
    settings: &Settings,
    scenarios: &[Scenario],
    pokemon: &[PokemonData],
    moves: &[MoveData],
) -> Result<(), Error> {
    let mut problems = Vec::new();
    let mut add = |p: String| {
        if problems.len() < MAX_PROBLEMS {
            problems.push(p);
        }
    };
    if pokemon.is_empty() {
        add("no pokemon".to_string());
    }
    if moves.is_empty() {
        add("no moves".to_string());
    }
    if settings.max_buff_stages <= 0 {
        add("settings.maxBuffStages is 0 or missing".to_string());
    }
    if settings.buff_divisor == 0.0 {
        add("settings.buffDivisor is 0 or missing".to_string());
    }
    for (i, s) in scenarios.iter().enumerate() {
        if s.slug.is_empty() {
            add(format!("rankingScenarios[{i}] has no slug"));
        }
    }

    let mut move_ids = HashSet::with_capacity(moves.len());
    for (i, m) in moves.iter().enumerate() {
        if m.move_id.is_empty() {
            add(format!("moves[{i}] has no moveId"));
        }
        if !move_ids.insert(m.move_id.as_str()) {
            add(format!("duplicate moveId {:?}", m.move_id));
        }
        if m.energy_gain != 0 && m.cooldown <= 0 {
            add(format!(
                "move {}: a fast move needs a positive cooldown, not {}",
                m.move_id, m.cooldown
            ));
        }
    }

    let mut ids = HashSet::with_capacity(pokemon.len());
    for (i, p) in pokemon.iter().enumerate() {
        if !valid_species_id(&p.species_id) {
            add(format!(
                "pokemon[{i}]: speciesId {:?} is not [a-z0-9_]+",
                p.species_id
            ));
        }
        if !ids.insert(p.species_id.as_str()) {
            add(format!("duplicate speciesId {:?}", p.species_id));
        }
        for id in p
            .fast_moves
            .iter()
            .chain(&p.charged_moves)
            .chain(&p.extra_charged_moves)
        {
            if !move_ids.contains(id.as_str()) {
                add(format!(
                    "pokemon {}: pool move {id:?} is not in moves",
                    p.species_id
                ));
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(Error::Invalid(problems))
    }
}

/// Whether `id` is non-empty and uses only `[a-z0-9_]`.
fn valid_species_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}
