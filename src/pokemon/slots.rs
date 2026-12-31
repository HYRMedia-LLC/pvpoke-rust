//! The fixed-size move lists of a Pokemon: the charged slots and the active charged moves. They do not
//! allocate, so a battle can change them in its loop.

use super::MoveId;

/// The number of charged slots: two charged moves and the extra charged move.
pub const CHARGED_SLOTS: usize = 3;

/// The selected charged moves: up to three slots, each a move or empty (a third slot can leave an earlier slot
/// empty).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChargedSlots {
    slots: [Option<MoveId>; CHARGED_SLOTS],
    len: u8,
}

impl ChargedSlots {
    /// The slots of these moves.
    pub fn of(moves: &[MoveId]) -> ChargedSlots {
        let mut s = ChargedSlots::default();
        for (i, &m) in moves.iter().enumerate() {
            s.set(i, Some(m));
        }
        s
    }

    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The slots, empty ones included.
    pub fn as_slice(&self) -> &[Option<MoveId>] {
        &self.slots[..self.len()]
    }

    /// The slots, empty ones included.
    pub fn iter(&self) -> std::iter::Copied<std::slice::Iter<'_, Option<MoveId>>> {
        self.as_slice().iter().copied()
    }

    /// The move of slot i; `None` for an empty slot or a slot past the end.
    pub fn get(&self, i: usize) -> Option<MoveId> {
        self.as_slice().get(i).copied().flatten()
    }

    /// The number of slots with a move.
    pub fn count(&self) -> usize {
        self.iter().flatten().count()
    }

    /// Sets slot i; the slots before it that do not exist are added empty. Panics for i past the third slot
    /// (the selection checks the index).
    pub fn set(&mut self, i: usize, m: Option<MoveId>) {
        assert!(i < CHARGED_SLOTS, "charged slot {i}");
        let n = self.len();
        if i > n {
            self.slots[n..i].fill(None);
        }
        self.slots[i] = m;
        self.len = self.len.max(i as u8 + 1);
    }

    /// Removes slot i; the later slots move down.
    pub fn remove(&mut self, i: usize) {
        let n = self.len();
        assert!(i < n, "remove charged slot {i} of {n}");
        self.slots.copy_within(i + 1..n, i);
        self.len -= 1;
        self.slots[self.len()] = None;
    }
}

/// How a Pokemon uses its charged moves, by charged slot. It waits for the energy of the move. A ready move that
/// knocks out an opponent without shields goes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Play {
    /// The slot to use while the opponent has shields.
    pub shielded: usize,
    /// The slot to use when the opponent has no shields.
    pub open: usize,
}

/// The selected charged moves sorted for use (`reset_moves`): the first one is the bait move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActiveMoves {
    ids: [Option<MoveId>; CHARGED_SLOTS],
    len: u8,
}

impl ActiveMoves {
    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, i: usize) -> MoveId {
        self.ids[..self.len()][i].expect("active move")
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = MoveId> + '_ {
        self.ids[..self.len()]
            .iter()
            .map(|m| m.expect("active move"))
    }

    pub(crate) fn clear(&mut self) {
        *self = ActiveMoves::default();
    }

    pub(crate) fn push(&mut self, m: MoveId) {
        self.ids[self.len()] = Some(m);
        self.len += 1;
    }

    pub(crate) fn swap(&mut self, i: usize, j: usize) {
        self.ids.swap(i, j);
    }

    /// Moves the first move to the end.
    pub(crate) fn rotate(&mut self) {
        let n = self.len();
        self.ids[..n].rotate_left(1);
    }
}
