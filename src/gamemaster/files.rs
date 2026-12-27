//! The per-cup data files: `overrides/<cup>/<cp>.json`, `groups/<group>.json` and
//! `rankings/<cup>/<category>/rankings-<cp>.json`. The caller reads the bytes; a missing file is the caller's
//! case (a cup and league without overrides has no file).

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Error;
use super::types::{GroupEntry, OverrideEntry, RankingEntry};

/// The part of a ranking entry that a ranking run reads. `rankings` checks the values.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct InputEntry<'a> {
    #[serde(borrow)]
    species_id: Cow<'a, str>,
    score: Value,
    #[serde(default)]
    moveset: Vec<Value>,
    #[serde(borrow, default)]
    moves: InputMoves<'a>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct InputMoves<'a> {
    #[serde(borrow, skip_serializing_if = "Vec::is_empty")]
    fast_moves: Vec<InputMove<'a>>,
    #[serde(borrow, skip_serializing_if = "Vec::is_empty")]
    charged_moves: Vec<InputMove<'a>>,
    #[serde(borrow, skip_serializing_if = "Vec::is_empty")]
    extra_charged_moves: Vec<InputMove<'a>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct InputMove<'a> {
    #[serde(borrow)]
    move_id: Cow<'a, str>,
}

/// Removes one leading UTF-8 byte order mark; four data files carry one.
pub fn strip_bom(b: &[u8]) -> &[u8] {
    b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)
}

/// Decodes an override file. Entries keep file order, duplicates included.
pub fn overrides(b: &[u8]) -> Result<Vec<OverrideEntry>, Error> {
    Ok(serde_json::from_slice(strip_bom(b))?)
}

/// Decodes a group file, sorted by species id (byte order, stable).
pub fn group(b: &[u8]) -> Result<Vec<GroupEntry>, Error> {
    let mut entries: Vec<GroupEntry> = serde_json::from_slice(strip_bom(b))?;
    entries.sort_by(|a, b| a.species_id.cmp(&b.species_id));
    Ok(entries)
}

/// Decodes a ranking file; the entries keep file order.
pub fn rankings(b: &[u8]) -> Result<Vec<RankingEntry>, Error> {
    Ok(serde_json::from_slice(strip_bom(b))?)
}

/// A ranking file with only the fields that a ranking run reads. An entry without a score is an error.
/// The score and the moveset keep the form that the file has. `scores` and `uses` are not read.
pub fn trim_rankings(b: &[u8]) -> Result<Vec<u8>, Error> {
    let mut entries: Vec<InputEntry<'_>> = serde_json::from_slice(strip_bom(b))?;
    for InputEntry { moves, .. } in &mut entries {
        moves.fast_moves.truncate(1);
        moves.charged_moves.truncate(2);
        moves.extra_charged_moves.truncate(1);
    }
    Ok(serde_json::to_vec(&entries)?)
}
