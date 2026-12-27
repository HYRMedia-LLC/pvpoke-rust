//! The moveset overrides.

use crate::gamemaster::{OverrideEntry, OverrideSet};
use crate::pokemon::{Arena, Error, Pokemon, select_extra_move, select_moveset};

/// `OverrideMoveset`: the override entry of the species from the first override set of this league and cup:
/// the fast move, the charged moves by index (index 2 goes to the extra charged slot; a list shorter than 2
/// clears slot 1), the first extra charged move when the species can use one, and the weight. A move id
/// outside the pool is added to the pool by `select_move`, and an id that the game master does not have is
/// `Error::UnknownMove`. It does not run `reset_moves`.
pub fn override_moveset(
    p: &mut Pokemon,
    league: i32,
    cup: &str,
    sets: &[OverrideSet],
    arena: &Arena,
) -> Result<(), Error> {
    let Some(set) = sets.iter().find(|s| s.league == league && s.cup == cup) else {
        return Ok(());
    };
    match set.find(&p.species_id) {
        Some(entry) => apply_override(p, entry, arena),
        None => Ok(()),
    }
}

/// The moves and the weight of an override entry. An unknown move id is an error before any move is selected,
/// because `select_move` ignores it. "none" is a charged move id that clears its slot.
pub(super) fn apply_override(
    p: &mut Pokemon,
    entry: &OverrideEntry,
    arena: &Arena,
) -> Result<(), Error> {
    let known = |id: &str| p.gm.new_move(id).is_some();
    let mut charged_ids = (entry.charged_moves.iter().flatten()).chain(&entry.extra_charged_moves);
    if !entry.fast_move.as_deref().is_none_or(known)
        || !charged_ids.all(|id| id == "none" || known(id))
    {
        return Err(Error::UnknownMove);
    }

    let charged = entry.charged_moves.as_deref();
    select_moveset(p, entry.fast_move.as_deref(), charged, arena)?;
    select_extra_move(p, entry.extra_charged_moves.first(), arena)?;
    if let Some(w) = entry.weight {
        p.weight_modifier = w;
    }
    Ok(())
}
