//! Direct-indexed turn bucket queue for `battle::dp::Search`: integer turns `0..FAST_TURNS` use O(1)
//! array+bitmap operations (zero `memmove`); negative, `>= FAST_TURNS`, fractional or NaN turns fall back to a
//! small sorted bucket list matching PvPoke's `DPQueue` order exactly.

pub(super) const NONE: u32 = u32::MAX;
const FAST_TURNS: usize = 256;

/// One state of the search, linked into its turn bucket by `next`.
#[derive(Clone, Copy, Debug)]
pub(super) struct State {
    pub energy: f64,
    pub opp_health: f64,
    pub turn: f64,
    /// The node of the last move in `nodes` (`NONE` when empty).
    pub moves: u32,
    /// The next state in the same turn bucket (`NONE` when last).
    pub next: u32,
    /// Opponent shields (0..=2 in normal battles).
    pub opp_shields: i32,
    /// The attack stage.
    pub buffs: i32,
}

#[derive(Clone, Copy, Debug)]
struct Bucket {
    turn: f64,
    head: u32,
    tail: u32,
}

#[inline(always)]
fn fast_turn(t: f64) -> Option<usize> {
    if t >= 0.0 && t < FAST_TURNS as f64 {
        let u = t as usize;
        if (u as f64) == t {
            return Some(u);
        }
    }
    None
}

/// Reused arena + turn-ordered bucket queue.
#[derive(Clone, Debug)]
pub(super) struct Queue {
    pub states: Vec<State>,
    fast_head: [u32; FAST_TURNS],
    fast_tail: [u32; FAST_TURNS],
    occupied: [u64; FAST_TURNS / 64],
    slow: Vec<Bucket>,
    nan_at: usize,
    slow_only: bool,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            states: Vec::new(),
            fast_head: [NONE; FAST_TURNS],
            fast_tail: [NONE; FAST_TURNS],
            occupied: [0; FAST_TURNS / 64],
            slow: Vec::new(),
            nan_at: 0,
            slow_only: false,
        }
    }
}

impl Queue {
    #[inline(always)]
    pub fn is_slow_only(&self) -> bool {
        self.slow_only
    }

    pub fn reset(&mut self) {
        self.states.clear();
        for (w, bits) in self.occupied.iter_mut().enumerate() {
            let mut b = *bits;
            while b != 0 {
                let tz = b.trailing_zeros() as usize;
                self.fast_head[w * 64 + tz] = NONE;
                b &= b - 1;
            }
            *bits = 0;
        }
        self.slow.clear();
        self.nan_at = 0;
        self.slow_only = false;
    }

    #[inline(always)]
    fn min_fast(&self) -> Option<usize> {
        for (w, &bits) in self.occupied.iter().enumerate() {
            if bits != 0 {
                return Some(w * 64 + bits.trailing_zeros() as usize);
            }
        }
        None
    }

    fn flush_fast_to_slow(&mut self) {
        self.slow_only = true;
        for w in 0..self.occupied.len() {
            let mut b = self.occupied[w];
            while b != 0 {
                let tz = b.trailing_zeros() as usize;
                let t = w * 64 + tz;
                let bucket = Bucket {
                    turn: t as f64,
                    head: self.fast_head[t],
                    tail: self.fast_tail[t],
                };
                self.fast_head[t] = NONE;
                let at = self.slow[..self.nan_at].partition_point(|x| x.turn < bucket.turn);
                self.slow.insert(at, bucket);
                self.nan_at += 1;
                b &= b - 1;
            }
            self.occupied[w] = 0;
        }
    }

    /// Inserts `st` after queued states with `turn <= st.turn` (`strict`: `turn < st.turn`).
    #[inline(always)]
    pub fn insert(&mut self, mut st: State, strict: bool) {
        let idx = u32::try_from(self.states.len()).expect("state count");
        let t = st.turn;
        if !self.slow_only
            && let Some(u) = fast_turn(t)
        {
            let head = self.fast_head[u];
            if head == NONE {
                st.next = NONE;
                self.states.push(st);
                self.fast_head[u] = idx;
                self.fast_tail[u] = idx;
                self.occupied[u >> 6] |= 1u64 << (u & 63);
            } else if strict {
                st.next = head;
                self.states.push(st);
                self.fast_head[u] = idx;
            } else {
                st.next = NONE;
                self.states.push(st);
                let tail = self.fast_tail[u];
                self.states[tail as usize].next = idx;
                self.fast_tail[u] = idx;
            }
            return;
        }
        self.insert_slow(st, idx, strict);
    }

    #[cold]
    fn insert_slow(&mut self, mut st: State, idx: u32, strict: bool) {
        let t = st.turn;
        if t.is_nan() {
            if !self.slow_only {
                self.flush_fast_to_slow();
            }
            st.next = NONE;
            self.states.push(st);
            self.slow.insert(
                0,
                Bucket {
                    turn: t,
                    head: idx,
                    tail: idx,
                },
            );
            self.nan_at = 0;
            return;
        }
        let at = self.slow[..self.nan_at].partition_point(|b| b.turn < t);
        if at < self.nan_at && self.slow[at].turn == t {
            let b = &mut self.slow[at];
            if strict {
                st.next = b.head;
                self.states.push(st);
                b.head = idx;
            } else {
                st.next = NONE;
                self.states.push(st);
                self.states[b.tail as usize].next = idx;
                b.tail = idx;
            }
            return;
        }
        st.next = NONE;
        self.states.push(st);
        self.slow.insert(
            at,
            Bucket {
                turn: t,
                head: idx,
                tail: idx,
            },
        );
        self.nan_at += 1;
    }

    #[inline(always)]
    pub fn pop_front(&mut self) -> Option<State> {
        if self.slow.is_empty() {
            let fu = self.min_fast()?;
            let idx = self.fast_head[fu];
            let st = self.states[idx as usize];
            if st.next == NONE {
                self.fast_head[fu] = NONE;
                self.occupied[fu >> 6] &= !(1u64 << (fu & 63));
            } else {
                self.fast_head[fu] = st.next;
            }
            return Some(st);
        }
        self.pop_front_with_slow()
    }

    #[cold]
    #[inline(never)]
    fn pop_front_with_slow(&mut self) -> Option<State> {
        let min_fast = self.min_fast();
        let use_slow = match (self.slow.first(), min_fast) {
            (None, None) => return None,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (Some(sb), Some(fu)) => sb.turn.is_nan() || sb.turn < fu as f64,
        };
        if use_slow {
            let first = &mut self.slow[0];
            let idx = first.head;
            let st = self.states[idx as usize];
            if st.next == NONE {
                self.remove_front_slow();
            } else {
                first.head = st.next;
            }
            return Some(st);
        }
        let fu = min_fast?;
        let idx = self.fast_head[fu];
        let st = self.states[idx as usize];
        if st.next == NONE {
            self.fast_head[fu] = NONE;
            self.occupied[fu >> 6] &= !(1u64 << (fu & 63));
        } else {
            self.fast_head[fu] = st.next;
        }
        Some(st)
    }

    fn remove_front_slow(&mut self) {
        self.slow.remove(0);
        if self.slow.is_empty() {
            self.nan_at = 0;
            self.slow_only = false;
        } else if self.nan_at > 0 {
            self.nan_at -= 1;
        } else {
            self.nan_at = self
                .slow
                .iter()
                .position(|b| b.turn.is_nan())
                .unwrap_or(self.slow.len());
        }
    }

    /// Walks the front-most bucket iff its turn equals `next_turn`, removing states for which `drop_state`
    /// returns true and reporting whether any remaining state satisfies `blocks_insert`.
    pub fn dedup_front_turn(
        &mut self,
        next_turn: f64,
        mut drop_state: impl FnMut(&State) -> bool,
        mut blocks_insert: impl FnMut(&State) -> bool,
    ) -> bool {
        let (in_fast, head, tail) = match (self.slow.first(), self.min_fast()) {
            (Some(sb), Some(fu)) if !sb.turn.is_nan() && sb.turn < fu as f64 => {
                if sb.turn != next_turn {
                    return true;
                }
                (None, sb.head, sb.tail)
            }
            (Some(sb), None) => {
                if sb.turn != next_turn {
                    return true;
                }
                (None, sb.head, sb.tail)
            }
            (_, Some(fu)) => {
                if fu as f64 != next_turn {
                    return true;
                }
                (Some(fu), self.fast_head[fu], self.fast_tail[fu])
            }
            (None, None) => return true,
        };

        let mut insert = true;
        let mut prev = NONE;
        let mut idx = head;
        let mut new_head = head;
        let mut new_tail = tail;
        while idx != NONE {
            let q = self.states[idx as usize];
            if drop_state(&q) {
                if prev == NONE {
                    new_head = q.next;
                } else {
                    self.states[prev as usize].next = q.next;
                }
                if new_tail == idx {
                    new_tail = prev;
                }
                idx = q.next;
                continue;
            }
            if blocks_insert(&q) {
                insert = false;
            }
            prev = idx;
            idx = q.next;
        }
        if let Some(fu) = in_fast {
            self.fast_head[fu] = new_head;
            self.fast_tail[fu] = new_tail;
            if new_head == NONE {
                self.occupied[fu >> 6] &= !(1u64 << (fu & 63));
            }
        } else if new_head == NONE {
            self.remove_front_slow();
        } else {
            let b = &mut self.slow[0];
            b.head = new_head;
            b.tail = new_tail;
        }
        insert
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    struct RefQueue(VecDeque<State>);

    impl RefQueue {
        fn new() -> Self {
            Self(VecDeque::new())
        }
        fn insert(&mut self, s: State) {
            let pos = self
                .0
                .iter()
                .position(|q| {
                    !matches!(
                        q.turn.partial_cmp(&s.turn),
                        Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
                    )
                })
                .unwrap_or(self.0.len());
            self.0.insert(pos, s);
        }
        fn insert_strict(&mut self, s: State) {
            let pos = self
                .0
                .iter()
                .position(|q| {
                    !matches!(q.turn.partial_cmp(&s.turn), Some(std::cmp::Ordering::Less))
                })
                .unwrap_or(self.0.len());
            self.0.insert(pos, s);
        }
        fn pop_front(&mut self) -> Option<State> {
            self.0.pop_front()
        }
        fn dedup_front_turn(
            &mut self,
            next_turn: f64,
            mut drop_state: impl FnMut(&State) -> bool,
            mut blocks_insert: impl FnMut(&State) -> bool,
        ) -> bool {
            let mut insert = true;
            let mut i = 0;
            while i < self.0.len() && self.0[i].turn == next_turn {
                if drop_state(&self.0[i]) {
                    self.0.remove(i);
                    continue;
                }
                if blocks_insert(&self.0[i]) {
                    insert = false;
                }
                i += 1;
            }
            insert
        }
    }

    #[test]
    fn prop_queue_matches_reference_vecdeque() {
        let mut rng: u64 = 0xD900_0001;
        let mut next = || {
            rng = rng.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = rng;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^ (z >> 31)
        };
        let mut q = Queue::default();
        for trial in 0..120 {
            q.reset();
            let mut r = RefQueue::new();
            for step in 0..80 {
                let op = (next() % 10) as u8;
                let turn = match next() % 12 {
                    0 => -((next() % 5 + 1) as f64),
                    1 => 256.0 + (next() % 20) as f64,
                    2 => (next() % 10) as f64 + 0.5,
                    3 => f64::NAN,
                    _ => (next() % 30) as f64,
                };
                let s = State {
                    energy: (next() % 100) as f64,
                    opp_health: (next() % 200) as f64,
                    turn,
                    opp_shields: (next() % 3) as i32,
                    moves: step as u32,
                    buffs: (next() % 9) as i32 - 4,
                    next: NONE,
                };
                match op {
                    0..=3 => {
                        q.insert(s, false);
                        r.insert(s);
                    }
                    4..=5 => {
                        q.insert(s, true);
                        r.insert_strict(s);
                    }
                    6..=7 => {
                        let got = q.pop_front();
                        let want = r.pop_front();
                        assert_eq!(got.is_some(), want.is_some(), "trial {trial} step {step}");
                        if let (Some(a), Some(b)) = (got, want) {
                            assert_eq!(a.moves, b.moves, "trial {trial} step {step}");
                            assert_eq!(a.turn.to_bits(), b.turn.to_bits());
                        }
                    }
                    _ => {
                        let e_thresh = (next() % 100) as f64;
                        let got = q.dedup_front_turn(
                            turn,
                            |x| x.energy < e_thresh,
                            |x| x.energy == e_thresh,
                        );
                        let want = r.dedup_front_turn(
                            turn,
                            |x| x.energy < e_thresh,
                            |x| x.energy == e_thresh,
                        );
                        assert_eq!(got, want, "dedup trial {trial} step {step}");
                    }
                }
            }
            while let Some(want) = r.pop_front() {
                let got = q.pop_front().expect("queue ended early");
                assert_eq!(got.moves, want.moves, "drain trial {trial}");
                assert_eq!(got.turn.to_bits(), want.turn.to_bits());
            }
            assert!(q.pop_front().is_none());
        }
    }

    #[test]
    fn bounded_queue_order() {
        const TURNS: [f64; 5] = [0.0, 63.0, 64.0, 255.0, 256.0];
        const INSERTS: usize = 2 * TURNS.len();
        const OPS: usize = INSERTS + 3;
        for trace in 0..OPS.pow(5) {
            let mut q = Queue::default();
            let mut reference = RefQueue::new();
            let mut code = trace;
            let mut history = [0; 5];
            for step in 0..history.len() {
                let op = code % OPS;
                code /= OPS;
                history[step] = op;
                let ops = &history[..=step];
                match op {
                    INSERTS => {
                        assert_eq!(
                            q.pop_front().map(|s| s.moves),
                            reference.pop_front().map(|s| s.moves),
                            "pop {ops:?}"
                        );
                    }
                    n if n == INSERTS + 1 => {
                        q.reset();
                        reference.0.clear();
                    }
                    n if n == INSERTS + 2 => {
                        let drop = |s: &State| s.moves.is_multiple_of(2);
                        let block = |s: &State| !s.moves.is_multiple_of(2);
                        assert_eq!(
                            q.dedup_front_turn(64.0, drop, block),
                            reference.dedup_front_turn(64.0, drop, block),
                            "dedup {ops:?}"
                        );
                    }
                    _ => {
                        let state = State {
                            turn: TURNS[op / 2],
                            moves: step as u32,
                            next: NONE,
                            energy: 0.0,
                            opp_health: 0.0,
                            opp_shields: 0,
                            buffs: 0,
                        };
                        let strict = op % 2 == 1;
                        q.insert(state, strict);
                        if strict {
                            reference.insert_strict(state);
                        } else {
                            reference.insert(state);
                        }
                    }
                }
            }
            for expected in reference.0 {
                assert_eq!(
                    q.pop_front().map(|s| s.moves),
                    Some(expected.moves),
                    "drain {history:?}"
                );
            }
            assert!(q.pop_front().is_none(), "extra state {history:?}");
        }
    }
}
