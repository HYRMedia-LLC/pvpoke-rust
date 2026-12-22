//! Prepare independent matchups on private battle lists. Commit rows in
//! reference order so that move usage sums and mirrored cells stay exact.

use std::sync::mpsc::sync_channel;
use std::thread;

use super::rows::{Add, Cell, CellScratch, Cells, Commit, Ratings, Row, Shape, symmetric};
use super::{Error, Setup};
use crate::pokemon::Pokemon;

/// Small cups cost less to run directly. Each worker has a copy of the
/// roster, so limit the count for narrow matrices and many-core machines.
pub(super) fn workers(rows: usize, targets: usize) -> usize {
    const MIN_CELLS: usize = 4_096;
    const MAX_WORKERS: usize = 32;
    const MIN_TARGETS_PER_WORKER: usize = 4;
    if rows.saturating_mul(targets) < MIN_CELLS {
        return 1;
    }
    thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_WORKERS)
        .min((targets / MIN_TARGETS_PER_WORKER).max(1))
}

/// Whether the matchups of p must be played in order. A form change can replace moves. The Aegislash and
/// Zap Cannon rules of the move reset can also change move properties that survive the next reset.
fn reset_changes_form_or_moves(p: &Pokemon) -> bool {
    let has = |id| p.charged_moves.iter().flatten().any(|m| p.mv(m).id() == id);
    p.form_change.is_some()
        || p.special.is_aegislash_shield()
        || (has("FOCUS_BLAST") && has("ZAP_CANNON"))
}

#[derive(Default)]
pub(super) struct PreparedRow {
    // Target column, ratings, and offsets of the two move usage slices.
    cells: Vec<(usize, Ratings, [usize; 3])>,
    usage: Vec<Add>,
    next: usize,
}

impl PreparedRow {
    pub fn take(&mut self, column: usize) -> Option<Cell<'_>> {
        let &(j, ratings, [a, b, c]) = self.cells.get(self.next)?;
        if j != column {
            return None;
        }
        self.next += 1;
        Some(Cell {
            ratings,
            usage: [&self.usage[a..b], &self.usage[b..c]],
            no_extra: [false; 2],
        })
    }

    fn build(cells: &mut Cells, shape: &Shape, ordered: &[bool], i: usize) -> Option<Self> {
        let mut row = Self::default();
        if ordered[i] {
            return Some(row);
        }
        let sym = symmetric(cells.scenario);
        // set_new_pokemon reads the previous slots. Leave the last real
        // battle before each ordered cell and at each row boundary in place.
        // This also refreshes the moves that scoring reads for this row.
        let mut real = shape
            .targets
            .iter()
            .copied()
            .enumerate()
            .filter(|&(_, t)| !shape.mirrored(sym, i, t))
            .peekable();
        while let Some((j, t)) = real.next() {
            if ordered[t] || real.peek().is_none_or(|&(_, next)| ordered[next]) {
                continue;
            }
            let reuse = shape.mirrored(sym, t, i);
            let cell = cells.play(i, t, reuse).ok()?;
            if cell.no_extra[0] || reuse && cell.no_extra[1] {
                return None;
            }
            let a = row.usage.len();
            row.usage.extend_from_slice(cell.usage[0]);
            let b = row.usage.len();
            if reuse {
                row.usage.extend_from_slice(cell.usage[1]);
            }
            row.cells.push((j, cell.ratings, [a, b, row.usage.len()]));
        }
        Some(row)
    }
}

pub(super) fn play(
    setup: &Setup,
    shape: &Shape,
    cells: &mut Cells,
    commit: &mut Commit,
    workers: usize,
) -> Result<(), Error> {
    let ordered: Vec<_> = cells.list.iter().map(reset_changes_form_or_moves).collect();
    let scenario = cells.scenario;
    thread::scope(|scope| {
        let mut readers = Vec::new();
        for start in 0..workers {
            let mut list = cells.list.to_vec();
            let ordered = &ordered;
            // Bound the number of rows waiting for earlier rows to finish.
            let (send, recv) = sync_channel(2);
            readers.push(recv);
            scope.spawn(move || {
                let mut worker = Cells {
                    battle: &mut setup.battle(),
                    list: &mut list,
                    scenario,
                    mode: setup.mode,
                    scratch: &mut CellScratch::default(),
                };
                for i in (start..shape.rows()).step_by(workers) {
                    // Replay a failed row on the original list so that the
                    // caller gets the first error in reference order.
                    let row =
                        PreparedRow::build(&mut worker, shape, ordered, i).unwrap_or_default();
                    if send.send(row).is_err() {
                        break;
                    }
                }
            });
        }
        for i in 0..shape.rows() {
            let mut row = readers[i % workers].recv().expect("worker stopped");
            commit.row(cells, &mut row)?;
        }
        Ok(())
    })
}

/// Each score pass reads the previous pass. Process disjoint slices and
/// collect them in row order to preserve ties and the first error.
pub(super) fn map_rows<T: Send>(
    rows: &mut [Row],
    workers: usize,
    f: impl Fn(usize, &mut Row) -> Result<T, Error> + Sync,
) -> Result<Vec<T>, Error> {
    let process = |start: usize, chunk: &mut [Row]| {
        chunk
            .iter_mut()
            .enumerate()
            .map(|(j, row)| f(start + j, row))
            .collect::<Result<Vec<_>, _>>()
    };
    if workers == 1 || rows.is_empty() {
        return process(0, rows);
    }
    let size = rows.len().div_ceil(workers);
    thread::scope(|scope| {
        let mut handles = Vec::new();
        let mut output = Vec::with_capacity(rows.len());
        for (i, chunk) in rows.chunks_mut(size).enumerate() {
            handles.push(scope.spawn(move || process(i * size, chunk)));
        }
        for handle in handles {
            output.extend(handle.join().expect("scoring worker stopped")?);
        }
        Ok(output)
    })
}
