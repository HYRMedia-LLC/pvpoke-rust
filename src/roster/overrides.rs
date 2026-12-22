//! The moveset overrides.

use crate::gamemaster::OverrideSet;
use crate::pokemon::{Arena, Error, MoveSlot, Pokemon, select_move};

/// `OverrideMoveset`: the override entry of the species from the first override set of this league and cup:
/// the fast move, the charged moves by index (index 2 goes to the extra charged slot; a list shorter than 2
/// clears slot 1), the first extra charged move when the species can use one, and the weight. A move id
/// outside the pool is added to the pool by `select_move`. It does not run `reset_moves`.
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
    let Some(entry) = set.find(&p.species_id) else {
        return Ok(());
    };

    if let Some(fast) = &entry.fast_move {
        select_move(p, MoveSlot::Fast, fast, 0, false, arena)?;
    }
    // An empty list clears slot 1; no list keeps the charged moves.
    if let Some(charged) = &entry.charged_moves {
        for (j, id) in charged.iter().enumerate() {
            select_move(p, MoveSlot::Charged, id, j, false, arena)?;
        }
        if charged.len() < 2 {
            select_move(p, MoveSlot::Charged, "none", 1, false, arena)?;
        }
    }
    if let Some(extra) = entry.extra_charged_moves.first()
        && p.data.has_third_charged_move()
    {
        select_move(p, MoveSlot::ExtraCharged, extra, 2, false, arena)?;
    }
    if let Some(w) = entry.weight {
        p.weight_modifier = w;
    }
    Ok(())
}
