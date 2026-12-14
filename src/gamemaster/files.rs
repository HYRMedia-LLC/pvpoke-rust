//! The per-cup data files: `overrides/<cup>/<cp>.json`, `groups/<group>.json` and
//! `rankings/<cup>/<category>/rankings-<cp>.json`. The caller reads the bytes; a missing file is the caller's
//! case (a cup and league without overrides has no file).

use super::Error;
use super::types::{GroupEntry, OverrideEntry, RankingEntry};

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
