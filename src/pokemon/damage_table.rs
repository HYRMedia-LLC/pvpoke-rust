//! The damage table of a battle.

use super::{Arena, MoveId, Pokemon, in_pool};

/// The table slot of a selected move: 0 for the fast move, 1 to 3 for the charged slots.
#[inline(always)]
fn table_slot(p: &Pokemon, m: MoveId) -> Option<usize> {
    if p.fast_move == Some(m) {
        return Some(0);
    }
    let slot = p
        .charged_moves
        .as_slice()
        .iter()
        .position(|&c| c == Some(m))?;
    Some(slot + 1)
}

const STAGE_OFFSET: i32 = 4; // stage -4 is index 0
const STAGES: usize = 9; // stages -4 to 4
const SLOTS: usize = 4; // the fast move and the charged slots 0 to 2
const CELLS: usize = STAGES * STAGES;
const WORDS: usize = CELLS.div_ceil(64);

/// The damage table of a battle: the damage of the selected moves of the Pokemon in its two
/// slots, by the attacker's attack stage and the defender's defense stage, filled with the formula on the first
/// use of each entry (charge 1 only). A half belongs to one attacker index and is valid for the damage version
/// of the attacker and of the defender (raised by every change of an input other than the stages and the
/// selected moves), and for one move in each slot.
///
/// The battle owns the table and calls `clear` when it starts and when it puts another Pokemon in a slot: the table
/// does not know which Pokemon it holds. A caller with its own table calls `clear` after it writes a stat or a type
/// of a Pokemon. Aegislash in Shield Form uses the attack of its Blade Form for charged moves, which
/// also depends on the league CP: that case does not use the table.
#[derive(Clone, Debug)]
pub struct DamageTable {
    half: [Half; 2],
}

#[derive(Clone, Debug)]
struct Half {
    /// Packed `(attacker.dmg_ver << 32) | defender.dmg_ver`.
    versions: u64,
    valid: bool,
    /// Move index (`m.index() as u32`) for slots 0..4 whose `base_damage[slot]` is populated; `u32::MAX` if empty.
    base_moves: [u32; SLOTS],
    base_damage: [i16; SLOTS],
    moves: [Option<MoveId>; SLOTS],
    filled: [[u64; WORDS]; SLOTS],
    /// A damage outside i16 is not stored.
    damage: [[i16; CELLS]; SLOTS],
}

impl Half {
    const EMPTY: Half = Half {
        versions: 0,
        valid: false,
        base_moves: [u32::MAX; SLOTS],
        base_damage: [0; SLOTS],
        moves: [None; SLOTS],
        filled: [[0; WORDS]; SLOTS],
        damage: [[0; CELLS]; SLOTS],
    };

    /// Empties the half when it holds the damage of other versions.
    #[inline(always)]
    fn use_versions(&mut self, versions: u64) {
        if !self.valid || self.versions != versions {
            self.valid = true;
            self.versions = versions;
            self.base_moves = [u32::MAX; SLOTS];
            self.moves = [None; SLOTS];
            self.filled = [[0; WORDS]; SLOTS];
        }
    }
}

impl Default for DamageTable {
    fn default() -> Self {
        DamageTable {
            half: [Half::EMPTY, Half::EMPTY],
        }
    }
}

#[inline(always)]
fn pack_versions(attacker: &Pokemon, defender: &Pokemon) -> u64 {
    (u64::from(attacker.dmg_ver) << 32) | u64::from(defender.dmg_ver)
}

impl DamageTable {
    /// Empties both halves.
    pub fn clear(&mut self) {
        for h in &mut self.half {
            h.valid = false;
        }
    }

    /// Seeds unbuffed `(0, 0)` base damages from `attacker`'s just-reset moves, preserving any already-cached
    /// buffed cells when `versions` already match. A selected move outside the pools can have an older damage, so the
    /// table calculates it.
    pub(crate) fn seed_base(&mut self, index: usize, attacker: &Pokemon, defender: &Pokemon) {
        if (attacker.stat_buffs[0] | defender.stat_buffs[1]) != 0
            || attacker.special.is_aegislash_shield()
            || !attacker
                .fast_move
                .into_iter()
                .chain(attacker.charged_moves.iter().flatten())
                .all(|m| in_pool(attacker, m))
        {
            return;
        }
        let ver = pack_versions(attacker, defender);
        let h = &mut self.half[index];
        h.use_versions(ver);
        if let Some(m) = attacker.fast_move
            && let Ok(v) = i16::try_from(attacker.mv(m).damage)
        {
            if h.moves[0] != Some(m) {
                h.moves[0] = Some(m);
                h.filled[0] = [0; WORDS];
            }
            h.base_damage[0] = v;
            h.base_moves[0] = m.index() as u32;
        }
        for (k, c) in attacker.charged_moves.as_slice().iter().enumerate() {
            if let Some(m) = *c
                && let Ok(v) = i16::try_from(attacker.mv(m).damage)
            {
                let slot = k + 1;
                if h.moves[slot] != Some(m) {
                    h.moves[slot] = Some(m);
                    h.filled[slot] = [0; WORDS];
                }
                h.base_damage[slot] = v;
                h.base_moves[slot] = m.index() as u32;
            }
        }
    }

    /// Restores `m.damage` on `attacker`'s selected moves from cached `(0, 0)` base damages when valid.
    /// Returns `true` if every selected move was restored from the table.
    pub(crate) fn restore_base_damages(
        &self,
        index: usize,
        attacker: &mut Pokemon,
        defender_dmg_ver: u32,
    ) -> bool {
        if attacker.special.is_aegislash_shield() {
            return false;
        }
        let ver = (u64::from(attacker.dmg_ver) << 32) | u64::from(defender_dmg_ver);
        let h = &self.half[index];
        if !h.valid || h.versions != ver {
            return false;
        }
        let Some(fm) = attacker.fast_move else {
            return false;
        };
        if h.base_moves[0] != fm.index() as u32 {
            return false;
        }
        let slots = attacker.charged_moves;
        for (k, c) in slots.as_slice().iter().enumerate() {
            if let Some(m) = *c
                && h.base_moves[k + 1] != m.index() as u32
            {
                return false;
            }
        }
        attacker.mv_mut(fm).damage = i32::from(h.base_damage[0]);
        for (k, c) in slots.as_slice().iter().enumerate() {
            if let Some(m) = *c {
                attacker.mv_mut(m).damage = i32::from(h.base_damage[k + 1]);
            }
        }
        true
    }

    /// Fast inline lookup for unbuffed `(0, 0)` cached damages.
    #[inline(always)]
    pub(crate) fn damage_fast(
        &self,
        index: usize,
        attacker: &Pokemon,
        defender: &Pokemon,
        m: MoveId,
    ) -> Option<i32> {
        let ver = pack_versions(attacker, defender);
        let h = &self.half[index];
        if h.valid
            && h.versions == ver
            && (attacker.stat_buffs[0] | defender.stat_buffs[1]) == 0
            && !attacker.special.is_aegislash_shield()
        {
            let raw = m.index() as u32;
            let bm = h.base_moves;
            if bm[0] == raw {
                return Some(i32::from(h.base_damage[0]));
            }
            if bm[1] == raw {
                return Some(i32::from(h.base_damage[1]));
            }
            if bm[2] == raw {
                return Some(i32::from(h.base_damage[2]));
            }
            if bm[3] == raw {
                return Some(i32::from(h.base_damage[3]));
            }
        }
        None
    }

    /// `DamageTo` with the table: the damage of move m of the attacker in slot `index` against the defender in
    /// the other slot.
    #[inline(always)]
    pub fn damage(
        &mut self,
        index: usize,
        attacker: &Pokemon,
        defender: &Pokemon,
        m: MoveId,
        arena: &Arena,
    ) -> i32 {
        if let Some(d) = self.damage_fast(index, attacker, defender, m) {
            return d;
        }
        self.damage_slow(index, attacker, defender, m, arena)
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn damage_slow(
        &mut self,
        index: usize,
        attacker: &Pokemon,
        defender: &Pokemon,
        m: MoveId,
        arena: &Arena,
    ) -> i32 {
        let Some(slot) = table_slot(attacker, m) else {
            return attacker.damage_to(m, &defender.defender(), arena);
        };
        if attacker.special.is_aegislash_shield() && attacker.mv(m).charged {
            return attacker.damage_to(m, &defender.defender(), arena);
        }
        let h = &mut self.half[index];
        let ver = pack_versions(attacker, defender);
        h.use_versions(ver);
        if h.moves[slot] != Some(m) {
            h.moves[slot] = Some(m);
            h.base_moves[slot] = u32::MAX;
            h.filled[slot] = [0; WORDS];
        }
        if (attacker.stat_buffs[0] | defender.stat_buffs[1]) == 0 {
            let d = attacker.damage_to(m, &defender.defender(), arena);
            if let Ok(v) = i16::try_from(d) {
                h.base_damage[slot] = v;
                h.base_moves[slot] = m.index() as u32;
            }
            return d;
        }
        let ai = attacker.stat_buffs[0] + STAGE_OFFSET;
        let di = defender.stat_buffs[1] + STAGE_OFFSET;
        let range = 0..STAGES as i32;
        if !range.contains(&ai) || !range.contains(&di) {
            return attacker.damage_to(m, &defender.defender(), arena);
        }
        let cell = ai as usize * STAGES + di as usize;
        let (word, bit) = (cell / 64, 1u64 << (cell % 64));
        if h.filled[slot][word] & bit != 0 {
            return i32::from(h.damage[slot][cell]);
        }
        let d = attacker.damage_to(m, &defender.defender(), arena);
        if let Ok(v) = i16::try_from(d) {
            h.damage[slot][cell] = v;
            h.filled[slot][word] |= bit;
        }
        d
    }
}
