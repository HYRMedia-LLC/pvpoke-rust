//! Move selection: the slots, custom moves and move replacement of a form change.

use super::new::push_move;
use super::slots::CHARGED_SLOTS;
use super::{Arena, Error, Move, MoveId, MoveSlot, Pokemon, generate_move_usage, initialize_move};
use crate::gamemaster::RankingEntry;

/// A move can go into a slot: a fast move gains energy, a charged move costs energy.
fn slot_accepts(slot: MoveSlot, m: &Move) -> Result<(), Error> {
    match slot {
        MoveSlot::Fast if m.energy_gain() == 0 => Err(Error::NoEnergyGain),
        MoveSlot::Charged | MoveSlot::ExtraCharged if m.energy() == 0 => Err(Error::NoEnergyCost),
        _ => Ok(()),
    }
}

/// A charged request for index 2 is an extra charged request.
fn slot_of(slot: MoveSlot, index: usize) -> MoveSlot {
    if slot == MoveSlot::Charged && index == 2 {
        MoveSlot::ExtraCharged
    } else {
        slot
    }
}

/// `SelectMove`: the first pool move with this id into the fast slot or charged slot `index`. It does not
/// run `reset_moves` (the caller does; `add_new_move` does).
///
/// Id "none" clears a charged slot: it removes the slot when there are fewer than 3, else empties it.
/// Selecting a charged move that equals the other slot's move replaces the other slot with the first pool
/// move that has a different id. An id that is in no pool is added to the pool as a custom move
/// (`add_new_move`), or, with `disallow_custom_addition`, selected as a new move that is in no pool (fast
/// and charged slots only). The form moves that `new` built are reused with `disallow_custom_addition`.
pub fn select_move(
    p: &mut Pokemon,
    slot: MoveSlot,
    id: &str,
    index: usize,
    disallow_custom_addition: bool,
    arena: &Arena,
) -> Result<(), Error> {
    let slot = slot_of(slot, index);
    if slot != MoveSlot::Fast && index >= CHARGED_SLOTS {
        return Err(Error::SlotIndex(index));
    }

    let mut found = p.find_in(slot.pool(p), id);
    if found.is_none() && disallow_custom_addition {
        found = p.find_in(&p.form_moves, id);
        if let Some(m) = found {
            initialize_move(p, m, arena);
        }
    }
    if let Some(m) = found {
        slot_accepts(slot, p.mv(m))?;
        match slot {
            MoveSlot::Fast => p.fast_move = Some(m),
            _ => p.charged_moves.set(index, Some(m)),
        }
    }

    // A charged move set to none clears the slot.
    if id == "none" && slot != MoveSlot::Fast {
        if p.charged_moves.len() < 3 {
            if index < p.charged_moves.len() {
                p.charged_moves.remove(index);
            }
        } else {
            p.charged_moves.set(index, None);
        }
    }

    // If identical charged moves are selected, select the first other one.
    if slot == MoveSlot::Charged && p.charged_moves.count() > 1 {
        let other_index = if index == 0 { 1 } else { 0 };
        let other = p
            .charged_moves
            .get(other_index)
            .ok_or(Error::NilChargedSlot)?;
        if p.mv(other).id() == id {
            let first_other = p
                .charged_move_pool
                .iter()
                .copied()
                .find(|&m| p.mv(m).id() != id);
            if let Some(m) = first_other {
                p.charged_moves.set(other_index, Some(m));
            }
        }
    }

    // A move that was not found is added to the pool.
    if found.is_none() {
        if !disallow_custom_addition {
            add_new_move(p, id, slot, true, index, arena)?;
        } else if slot != MoveSlot::ExtraCharged {
            // There is no extra charged case: the call does nothing for that slot.
            let t = p.gm.new_move(id).ok_or(Error::UnknownMove)?;
            let mv = Move::new(t);
            slot_accepts(slot, &mv)?;
            let m = push_move(p, mv);
            match slot {
                MoveSlot::Fast => p.fast_move = Some(m),
                _ => p.charged_moves.set(index, Some(m)),
            }
            initialize_move(p, m, arena);
        }
    }
    Ok(())
}

/// `CheckMoves`: the selected fast move gains energy and each selected charged move costs energy.
pub fn check_moves(p: &Pokemon) -> Result<(), Error> {
    if let Some(m) = p.fast_move {
        slot_accepts(MoveSlot::Fast, p.mv(m))?;
    }
    for m in p.charged_moves.iter().flatten() {
        slot_accepts(MoveSlot::Charged, p.mv(m))?;
    }
    Ok(())
}

/// `AddNewMove`: a new custom move in the pool of the slot (a charged request for index 2 adds to the
/// extra pool), selected when `select_new_move` is set. The pool is not sorted again. A move the Pokemon
/// already knows is not added (extra charged moves are exempt), only selected. It ends with `reset_moves`
/// when it added the move. It reports whether the move was added (false for an unknown id, "none" or a
/// known move).
pub fn add_new_move(
    p: &mut Pokemon,
    id: &str,
    slot: MoveSlot,
    select_new_move: bool,
    index: usize,
    arena: &Arena,
) -> Result<bool, Error> {
    let Some(t) = p.gm.new_move(id) else {
        return Ok(false);
    };
    let mut mv = Move::new(t);
    let slot = slot_of(slot, index);
    if select_new_move {
        slot_accepts(slot, &mv)?;
    }

    // Do not add a move that is already in the pools: select it.
    if slot != MoveSlot::ExtraCharged && knows_move(p, id) {
        if select_new_move {
            select_move(p, slot, id, index, true, arena)?;
        }
        return Ok(false);
    }

    mv.is_custom = true;
    let m = push_move(p, mv);
    match slot {
        MoveSlot::Fast => p.fast_move_pool.push(m),
        MoveSlot::Charged => p.charged_move_pool.push(m),
        MoveSlot::ExtraCharged => p.extra_charged_move_pool.push(m),
    }
    if select_new_move {
        select_move(p, slot, id, index, true, arena)?;
    }
    p.reset_moves(arena);
    Ok(true)
}

/// `ReplaceMove`: swaps a selected move for another in a form change (Morpeko, Aegislash). For the fast
/// slot it selects `new_id` when the fast move is `old_id`; for the charged slots it selects `new_id` into
/// the first slot that holds `old_id`. Both select with no custom addition. The caller runs `reset_moves`.
/// An empty charged slot before the match is `Error::NilChargedSlot` with nothing changed.
pub fn replace_move(
    p: &mut Pokemon,
    slot: MoveSlot,
    old_id: &str,
    new_id: &str,
    arena: &Arena,
) -> Result<(), Error> {
    match slot {
        MoveSlot::Fast => {
            if p.fast_move.is_some_and(|m| p.mv(m).id() == old_id) {
                return select_move(p, MoveSlot::Fast, new_id, 0, true, arena);
            }
        }
        MoveSlot::Charged => {
            let mut index = None;
            for (i, m) in p.charged_moves.iter().enumerate() {
                let m: MoveId = m.ok_or(Error::NilChargedSlot)?;
                if p.mv(m).id() == old_id {
                    index = Some(i);
                    break;
                }
            }
            if let Some(i) = index {
                return select_move(p, MoveSlot::Charged, new_id, i, true, arena);
            }
        }
        MoveSlot::ExtraCharged => {}
    }
    Ok(())
}

/// Selects an explicit moveset with `select_move`, which adds a move outside the pools to its pool. No fast move
/// keeps the fast move, and no charged list keeps the charged moves. The third charged move goes into the extra
/// slot. A list with fewer than two moves clears slot 1, and the id "none" clears its slot. It does not run
/// `reset_moves`.
pub fn select_moveset<S: AsRef<str>>(
    p: &mut Pokemon,
    fast: Option<&str>,
    charged: Option<&[S]>,
    arena: &Arena,
) -> Result<(), Error> {
    if let Some(fast) = fast {
        select_move(p, MoveSlot::Fast, fast, 0, false, arena)?;
    }
    let Some(charged) = charged else {
        return Ok(());
    };
    for (i, id) in charged.iter().enumerate() {
        select_move(p, MoveSlot::Charged, id.as_ref(), i, false, arena)?;
    }
    if charged.len() < 2 {
        select_move(p, MoveSlot::Charged, "none", 1, false, arena)?;
    }
    Ok(())
}

/// Selects the extra charged move when there is one and the species can use it.
pub(crate) fn select_extra_move(
    p: &mut Pokemon,
    id: Option<impl AsRef<str>>,
    arena: &Arena,
) -> Result<(), Error> {
    match id {
        Some(id) if p.data.has_third_charged_move() => {
            select_move(p, MoveSlot::ExtraCharged, id.as_ref(), 2, false, arena)
        }
        _ => Ok(()),
    }
}

/// `SelectRecommendedMoveset`: the moveset of the first entry of the species in `rankings` (the overall
/// ranking file that the arena's cup reads, the "all" file for a custom cup): the fast move, the charged moves
/// (an empty second slot without one) and, for a Pokemon that can use one, the extra charged move; then
/// `reset_moves`, and `overall` takes the entry's score. A species without an entry gets
/// `auto_select_moves(2)`. Without a ranking file (`None`) nothing changes.
pub fn select_recommended_moveset(
    p: &mut Pokemon,
    rankings: Option<&[RankingEntry]>,
    arena: &Arena,
) -> Result<(), Error> {
    let Some(rankings) = rankings else {
        return Ok(());
    };
    let Some(r) = rankings.iter().find(|r| r.species_id == p.species_id) else {
        return auto_select_moves(p, 2, arena);
    };
    let mut ids = r.moveset.iter();
    let fast = ids.next().map(String::as_str);
    let charged: Vec<&String> = ids.by_ref().take(2).collect();
    select_moveset(p, fast, Some(&charged), arena)?;
    select_extra_move(p, ids.next(), arena)?;
    p.reset_moves(arena);
    p.overall = r.score;
    Ok(())
}

/// `AutoSelectMoves`: the fast move and the `count` charged moves (1 or 2) with the highest move usage.
/// With count 1, or with one charged move, the second slot keeps its move. Smeargle always gets one
/// charged move. It does not run `reset_moves` at the end.
pub fn auto_select_moves(p: &mut Pokemon, count: usize, arena: &Arena) -> Result<(), Error> {
    let usage = generate_move_usage(p, 1.0, arena)?;
    let (Some(fast), Some(charged)) = (usage.fast.first(), usage.charged.first()) else {
        return Err(Error::NoUsage);
    };
    select_move(p, MoveSlot::Fast, fast.move_id, 0, false, arena)?;
    select_move(p, MoveSlot::Charged, charged.move_id, 0, false, arena)?;

    let smeargle = p.species_id == "smeargle";
    if usage.charged.len() > 1 && count > 1 && !smeargle {
        let second = usage.charged[1].move_id;
        select_move(p, MoveSlot::Charged, second, 1, false, arena)?;
        select_extra_move(p, usage.extra.first().map(|u| u.move_id), arena)?;
    } else if smeargle {
        select_move(p, MoveSlot::Charged, "none", 1, false, arena)?;
    }
    Ok(())
}

/// Whether the move id (any case) is in one of the three pools of p.
pub fn knows_move(p: &Pokemon, id: &str) -> bool {
    let id = id.to_uppercase();
    [
        &p.fast_move_pool,
        &p.charged_move_pool,
        &p.extra_charged_move_pool,
    ]
    .iter()
    .any(|pool| p.find_in(pool, &id).is_some())
}

/// Whether a fast pool move of p (not a Hidden Power) or a charged pool move has this type name. The extra
/// charged pool is not searched.
pub fn knows_move_type(p: &Pokemon, move_type: &str) -> bool {
    let fast = p.fast_move_pool.iter().map(|&m| p.mv(m));
    let charged = p.charged_move_pool.iter().map(|&m| p.mv(m));
    fast.filter(|m| !m.id().contains("HIDDEN_POWER"))
        .chain(charged)
        .any(|m| m.move_type().as_str() == move_type)
}

/// `RemoveMove`: the first move with this id leaves the charged pool of p; whether one did. A selected move stays
/// selected until the caller selects a replacement.
pub fn remove_move(p: &mut Pokemon, id: &str) -> bool {
    let index = p.charged_move_pool.iter().position(|&m| p.mv(m).id() == id);
    if let Some(i) = index {
        p.charged_move_pool.remove(i);
    }
    index.is_some()
}
