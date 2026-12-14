//! Move selection: the slots, custom moves and move replacement of a form change.

use super::slots::CHARGED_SLOTS;
use super::{Arena, Error, Move, MoveId, MoveSlot, Pokemon};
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

impl<'gm> Pokemon<'gm> {
    /// `SelectMove`: the first pool move with this id into the fast slot or charged slot `index`. It does not
    /// run `reset_moves` (the caller does; `add_new_move` does).
    ///
    /// Id "none" clears a charged slot: it removes the slot when there are fewer than 3, else empties it.
    /// Selecting a charged move that equals the other slot's move replaces the other slot with the first pool
    /// move that has a different id. An id that is in no pool is added to the pool as a custom move
    /// (`add_new_move`), or, with `disallow_custom_addition`, selected as a new move that is in no pool (fast
    /// and charged slots only). The form moves that `new` built are reused with `disallow_custom_addition`.
    pub fn select_move(
        &mut self,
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

        let mut found = self.find_in(self.pool(slot), id);
        if found.is_none() && disallow_custom_addition {
            found = self.find_in(&self.form_moves, id);
            if let Some(m) = found {
                self.initialize_move(m, arena);
            }
        }
        if let Some(m) = found {
            slot_accepts(slot, self.mv(m))?;
            match slot {
                MoveSlot::Fast => self.fast_move = Some(m),
                _ => self.charged_moves.set(index, Some(m)),
            }
        }

        // A charged move set to none clears the slot.
        if id == "none" && slot != MoveSlot::Fast {
            if self.charged_moves.len() < 3 {
                if index < self.charged_moves.len() {
                    self.charged_moves.remove(index);
                }
            } else {
                self.charged_moves.set(index, None);
            }
        }

        // If identical charged moves are selected, select the first other one.
        if slot == MoveSlot::Charged && self.charged_moves.count() > 1 {
            let other_index = if index == 0 { 1 } else { 0 };
            let other = self
                .charged_moves
                .get(other_index)
                .ok_or(Error::NilChargedSlot)?;
            if self.mv(other).id() == id {
                let first_other = self
                    .charged_move_pool
                    .iter()
                    .copied()
                    .find(|&m| self.mv(m).id() != id);
                if let Some(m) = first_other {
                    self.charged_moves.set(other_index, Some(m));
                }
            }
        }

        // A move that was not found is added to the pool.
        if found.is_none() {
            if !disallow_custom_addition {
                self.add_new_move(id, slot, true, index, arena)?;
            } else if slot != MoveSlot::ExtraCharged {
                // There is no extra charged case: the call does nothing for that slot.
                let t = self.gm.new_move(id).ok_or(Error::UnknownMove)?;
                let mv = Move::new(t);
                slot_accepts(slot, &mv)?;
                let m = self.push_move(mv);
                match slot {
                    MoveSlot::Fast => self.fast_move = Some(m),
                    _ => self.charged_moves.set(index, Some(m)),
                }
                self.initialize_move(m, arena);
            }
        }
        Ok(())
    }

    /// `CheckMoves`: the selected fast move gains energy and each selected charged move costs energy.
    pub fn check_moves(&self) -> Result<(), Error> {
        if let Some(m) = self.fast_move {
            slot_accepts(MoveSlot::Fast, self.mv(m))?;
        }
        for m in self.charged_moves.iter().flatten() {
            slot_accepts(MoveSlot::Charged, self.mv(m))?;
        }
        Ok(())
    }

    /// `AddNewMove`: a new custom move in the pool of the slot (a charged request for index 2 adds to the
    /// extra pool), selected when `select_new_move` is set. The pool is not sorted again. A move the Pokemon
    /// already knows is not added (extra charged moves are exempt), only selected. It ends with `reset_moves`
    /// when it added the move. It reports whether the move was added (false for an unknown id, "none" or a
    /// known move).
    pub fn add_new_move(
        &mut self,
        id: &str,
        slot: MoveSlot,
        select_new_move: bool,
        index: usize,
        arena: &Arena,
    ) -> Result<bool, Error> {
        let Some(t) = self.gm.new_move(id) else {
            return Ok(false);
        };
        let mut mv = Move::new(t);
        let slot = slot_of(slot, index);
        if select_new_move {
            slot_accepts(slot, &mv)?;
        }

        // Do not add a move that is already in the pools: select it.
        if slot != MoveSlot::ExtraCharged && self.knows_move(id) {
            if select_new_move {
                self.select_move(slot, id, index, true, arena)?;
            }
            return Ok(false);
        }

        mv.is_custom = true;
        let m = self.push_move(mv);
        match slot {
            MoveSlot::Fast => self.fast_move_pool.push(m),
            MoveSlot::Charged => self.charged_move_pool.push(m),
            MoveSlot::ExtraCharged => self.extra_charged_move_pool.push(m),
        }
        if select_new_move {
            self.select_move(slot, id, index, true, arena)?;
        }
        self.reset_moves(arena);
        Ok(true)
    }

    /// `ReplaceMove`: swaps a selected move for another in a form change (Morpeko, Aegislash). For the fast
    /// slot it selects `new_id` when the fast move is `old_id`; for the charged slots it selects `new_id` into
    /// the first slot that holds `old_id`. Both select with no custom addition. The caller runs `reset_moves`.
    /// An empty charged slot before the match is `Error::NilChargedSlot` with nothing changed.
    pub fn replace_move(
        &mut self,
        slot: MoveSlot,
        old_id: &str,
        new_id: &str,
        arena: &Arena,
    ) -> Result<(), Error> {
        match slot {
            MoveSlot::Fast => {
                if self.fast_move.is_some_and(|m| self.mv(m).id() == old_id) {
                    return self.select_move(MoveSlot::Fast, new_id, 0, true, arena);
                }
            }
            MoveSlot::Charged => {
                let mut index = None;
                for (i, m) in self.charged_moves.iter().enumerate() {
                    let m: MoveId = m.ok_or(Error::NilChargedSlot)?;
                    if self.mv(m).id() == old_id {
                        index = Some(i);
                        break;
                    }
                }
                if let Some(i) = index {
                    return self.select_move(MoveSlot::Charged, new_id, i, true, arena);
                }
            }
            MoveSlot::ExtraCharged => {}
        }
        Ok(())
    }

    /// `SelectRecommendedMoveset`: the moveset of the first entry of the species in `rankings` (the overall
    /// ranking file that the arena's cup reads, the "all" file for a custom cup): the fast move, the charged moves
    /// (an empty second slot without one) and, for a Pokemon that can use one, the extra charged move; then
    /// `reset_moves`, and `overall` takes the entry's score. A species without an entry gets
    /// `auto_select_moves(2)`. Without a ranking file (`None`) nothing changes.
    pub fn select_recommended_moveset(
        &mut self,
        rankings: Option<&[RankingEntry]>,
        arena: &Arena,
    ) -> Result<(), Error> {
        let Some(rankings) = rankings else {
            return Ok(());
        };
        let Some(r) = rankings.iter().find(|r| r.species_id == self.species_id) else {
            return self.auto_select_moves(2, arena);
        };
        let moveset = &r.moveset;
        if let Some(fast) = moveset.first() {
            self.select_move(MoveSlot::Fast, fast, 0, false, arena)?;
        }
        if let Some(first) = moveset.get(1) {
            self.select_move(MoveSlot::Charged, first, 0, false, arena)?;
        }
        let second = moveset.get(2).map_or("none", String::as_str);
        self.select_move(MoveSlot::Charged, second, 1, false, arena)?;
        if let Some(extra) = moveset.get(3)
            && self.has_third_charged_move()
        {
            self.select_move(MoveSlot::ExtraCharged, extra, 2, false, arena)?;
        }
        self.reset_moves(arena);
        self.overall = r.score;
        Ok(())
    }
}
