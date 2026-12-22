//! The static plan of a scenario: which real cell gives each readout that depends on history. A readout is the
//! state of a Pokemon after the last real cell, in the reference order, that involves it before the read:
//! before its row starts (the species name) and after the scenario (the final pass, and the state that the next
//! scenario starts from). A worker takes a snapshot there, and plays the move usage of a target only where a result
//! reads it.

use super::rows::{Shape, symmetric};
use crate::gamemaster::Scenario;

/// A side of a real cell: the Pokemon of the row, or the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Row,
    Target,
}

/// What a snapshot of list Pokemon x is for: the species name when the row of x starts, or the state of x
/// after the scenario.
#[derive(Clone, Copy, Debug)]
pub(super) enum Need {
    RowStart(usize),
    Last(usize),
}

/// A snapshot that a row gives: of one side, after its real cell against target index j.
#[derive(Clone, Copy, Debug)]
pub(super) struct Request {
    pub j: usize,
    pub side: Side,
    pub need: Need,
}

/// The static plan of a scenario: the real cell that gives each readout. A Pokemon without a real cell before
/// a read keeps the state of the previous scenario (or the state as built).
pub(super) struct Plan {
    pub symmetric: bool,
    /// The snapshots of each row, in target order.
    pub requests: Vec<Vec<Request>>,
}

impl Plan {
    pub fn new(shape: &Shape, sc: &Scenario) -> Plan {
        let symmetric = symmetric(sc);
        let n = shape.rows();
        // The last real cell with each list Pokemon so far: (row, target index, side).
        let mut last: Vec<Option<(usize, usize, Side)>> = vec![None; n];
        let mut requests: Vec<Vec<Request>> = vec![Vec::new(); n];
        let mut ask = |at: Option<(usize, usize, Side)>, need: Need| {
            if let Some((r, j, side)) = at {
                requests[r].push(Request { j, side, need });
            }
        };
        for i in 0..n {
            ask(last[i], Need::RowStart(i));
            for (j, &t) in shape.targets.iter().enumerate() {
                if shape.mirrored(symmetric, i, t) {
                    continue;
                }
                last[i] = Some((i, j, Side::Row));
                if t != i {
                    last[t] = Some((i, j, Side::Target));
                }
            }
        }
        for (x, &at) in last.iter().enumerate() {
            ask(at, Need::Last(x));
        }
        for r in &mut requests {
            r.sort_by_key(|q| q.j);
        }
        Plan {
            symmetric,
            requests,
        }
    }

    /// Whether a snapshot of the target follows the real cell of row i against target index j: the target's
    /// move usage must run there, for its side effect on the target's moves.
    pub fn reads_target(&self, i: usize, j: usize) -> bool {
        self.requests[i]
            .iter()
            .any(|q| q.j == j && q.side == Side::Target)
    }

    /// Whether a snapshot of the row Pokemon follows the real cell of row i against target index j.
    pub fn reads_row(&self, i: usize, j: usize) -> bool {
        self.requests[i]
            .iter()
            .any(|q| q.j == j && q.side == Side::Row)
    }
}
