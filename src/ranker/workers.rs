//! The battles of a run. For each row `i` and target `t`, all scenarios with a real cell for `(i, t)` run
//! back-to-back on one worker: the damage table stays valid, and a pair whose forms and moves cannot change in
//! battle reuses the move usage of an earlier scenario that ended with the same stat stages.
//!
//! Each worker owns a copy of the list as built and its `Battle`. With one worker, the calling thread plays the
//! battles. The calling thread commits each row in the reference order (`commit::Committer`), so the output does not
//! depend on the number of workers.
//!
//! A Pokemon that starts its battles with a move outside its pools (Morpeko in Hangry Mode) carries the damage of this
//! move from one battle to the next. A list with such a Pokemon runs on one worker in the reference order (`in_order`).

use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use super::commit::{Committer, Ranker, RowOut, Snapshot};
use super::plan::{Plan, Side};
use super::rows::{CellScratch, Ratings, Shape, play_auto, side_usage, simulate_force};
use super::{Error, MoveSelectMode, RunObserver, RunOptions, RunResult, check_canceled};
use crate::battle::Battle;
use crate::gamemaster::Scenario;
use crate::pokemon::{Pokemon, has_unique_pool_ids, starts_outside_pools};

/// The number of workers for a run without `RunOptions::workers`. A small cup costs less to run directly, and each
/// worker has a copy of the list.
pub(super) fn default_workers(rows: usize, targets: usize) -> usize {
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

/// What a scenario can reuse of an earlier one, from the moves and the forms of a Pokemon.
struct Reuse {
    /// The reset and the move usage of the Pokemon: a battle cannot change its form or its moves.
    own: bool,
    /// The ones of its opponent: a battle cannot change its form.
    opponent: bool,
    unique_pools: bool,
}

impl Reuse {
    fn of(p: &Pokemon) -> Reuse {
        let has = |id| p.charged_moves.iter().flatten().any(|m| p.mv(m).id() == id);
        let no_form = p.form_change.is_none();
        Reuse {
            // The reset of a Pokemon with Focus Blast and Zap Cannon can change the stat changes of Focus Blast.
            own: no_form && !(has("FOCUS_BLAST") && has("ZAP_CANNON")),
            opponent: no_form,
            unique_pools: has_unique_pool_ids(p),
        }
    }
}

/// What every worker reads of a run: the shape of the matchups, what each list Pokemon lets a scenario reuse, and the
/// scenarios with their plans.
struct Job<'a> {
    shape: &'a Shape,
    reuse: Vec<Reuse>,
    plans: Vec<Plan>,
    scenarios: &'a [Scenario],
    mode: MoveSelectMode,
}

impl Job<'_> {
    /// An empty result for each of these scenarios of row `i`, with room for its real cells.
    fn row_outs<'gm>(&self, i: usize, scenarios: Range<usize>) -> Vec<RowOut<'gm>> {
        let shape = self.shape;
        self.plans[scenarios]
            .iter()
            .map(|plan| {
                let mut real_count = 0usize;
                let mut theirs_len = 0usize;
                for &t in &shape.targets {
                    if !shape.mirrored(plan.symmetric, i, t) {
                        real_count += 1;
                        if shape.mirrored(plan.symmetric, t, i) {
                            theirs_len += shape.pool(t);
                        }
                    }
                }
                RowOut {
                    ratings: Vec::with_capacity(real_count),
                    no_extra: Vec::with_capacity(real_count),
                    mine: Vec::with_capacity(real_count * shape.pool(i)),
                    theirs: Vec::with_capacity(theirs_len),
                    error: None,
                    stops: false,
                    snaps: Vec::new(),
                }
            })
            .collect()
    }
}

/// The post-battle stat stages that a move usage reads: the attack stage of its Pokemon and the defense stage of
/// the opponent.
type Stages = (i32, i32);

/// The pair of row `i` and target `t` (target index `j`) while its scenarios run back-to-back. The arrays hold the
/// row side, then the target side.
struct Pair {
    i: usize,
    j: usize,
    t: usize,
    /// Whether a scenario can reuse the reset and the move usage of an earlier one.
    reusable: [bool; 2],
    /// Whether the battle holds the pair.
    loaded: bool,
    /// Whether the next battle can reset from the damage table.
    reset_clean: [bool; 2],
    /// The stages of the usage in `CellScratch::cached`, and whether it lacked the extra charged moves.
    cached: [Option<(Stages, bool)>; 2],
}

impl Pair {
    fn new(job: &Job, i: usize, j: usize, t: usize) -> Pair {
        let distinct = job.mode == MoveSelectMode::Force && i != t;
        let reusable = |own: usize, opponent: usize| {
            distinct && job.reuse[own].own && job.reuse[opponent].opponent
        };
        Pair {
            i,
            j,
            t,
            reusable: [reusable(i, t), reusable(t, i)],
            loaded: false,
            reset_clean: [false; 2],
            cached: [None; 2],
        }
    }
}

/// The move usage of one side of a cell: whether it lacked the extra charged moves its pool needs, and whether the
/// aligned usage is the one of an earlier scenario (`CellScratch::cached`).
#[derive(Clone, Copy, Default)]
struct SideUsage {
    no_extra: bool,
    from_cache: bool,
}

/// A worker: its own battle, buffers and copy of the list as built.
struct Worker<'gm> {
    battle: Battle,
    list: Vec<Pokemon<'gm>>,
    scratch: CellScratch<'gm>,
    played: usize,
}

impl<'gm> Worker<'gm> {
    fn new(ranker: &Ranker<'gm, '_, '_>) -> Worker<'gm> {
        Worker {
            battle: ranker.setup.battle(),
            list: ranker.list.clone(),
            scratch: CellScratch::default(),
            played: 0,
        }
    }

    /// Plays row `i` in these scenarios.
    fn row(&mut self, job: &Job, i: usize, scenarios: Range<usize>) -> Vec<RowOut<'gm>> {
        let mut outs = job.row_outs(i, scenarios.clone());
        let mut req_pos = vec![0usize; outs.len()];
        let mut active = outs.len();
        for (j, &t) in job.shape.targets.iter().enumerate() {
            if active == 0 {
                break;
            }
            let mut pair = Pair::new(job, i, j, t);
            for (n, (out, k)) in outs.iter_mut().zip(scenarios.clone()).enumerate() {
                let plan = &job.plans[k];
                if out.stops || job.shape.mirrored(plan.symmetric, i, t) {
                    continue;
                }
                if let Err(e) = self.play(job, &mut pair, k, out) {
                    out.error = Some(e);
                    out.stops = true;
                }
                if out.stops {
                    active -= 1;
                    continue;
                }
                self.take_snapshots(plan, &pair, &mut req_pos[n], out);
            }
        }
        outs
    }

    /// Plays the cell of a pair in scenario `k` and records its ratings and move usage. A side without the extra
    /// charged moves that a reader needs stops the row; an error records nothing of the cell.
    #[inline(always)]
    fn play(
        &mut self,
        job: &Job,
        pair: &mut Pair,
        k: usize,
        out: &mut RowOut<'gm>,
    ) -> Result<(), Error> {
        let (i, t) = (pair.i, pair.t);
        let plan = &job.plans[k];
        let ratings = self.ratings(job, pair, &job.scenarios[k])?;
        let row = self.row_usage(job, pair, plan)?;
        // The move usage of the target runs only when a result reads it.
        let reused = job.shape.mirrored(plan.symmetric, t, i);
        let reads_target = plan.reads_target(i, pair.j);
        let target = if reused || t == i || reads_target {
            self.usage(job, pair, 1, reads_target)?
        } else {
            SideUsage::default()
        };

        out.ratings.push(ratings);
        out.no_extra.push([row.no_extra, target.no_extra]);
        if row.no_extra {
            out.stops = true;
            return Ok(());
        }
        out.mine
            .extend_from_slice(self.scratch.side(0, row.from_cache));
        if reused {
            if target.no_extra {
                out.stops = true;
                return Ok(());
            }
            out.theirs
                .extend_from_slice(self.scratch.side(1, target.from_cache));
        }
        Ok(())
    }

    /// The battle of a pair in a scenario and its ratings.
    #[inline(always)]
    fn ratings(&mut self, job: &Job, pair: &mut Pair, sc: &Scenario) -> Result<Ratings, Error> {
        let (b, list, cell) = (&mut self.battle, &mut self.list, (pair.i, pair.t));
        self.played += 1;
        if job.mode != MoveSelectMode::Force {
            return play_auto(b, list, cell, &mut self.scratch);
        }
        let clear_table = !std::mem::replace(&mut pair.loaded, true);
        let ratings = simulate_force(b, list, cell, sc, clear_table, pair.reset_clean)?;
        pair.reset_clean = pair.reusable;
        Ok(ratings)
    }

    /// The move usage of the row Pokemon after a battle; outside force mode `play_auto` has computed it.
    #[inline(always)]
    fn row_usage(&mut self, job: &Job, pair: &mut Pair, plan: &Plan) -> Result<SideUsage, Error> {
        if job.mode != MoveSelectMode::Force {
            return Ok(SideUsage {
                no_extra: self.scratch.no_extra[0],
                from_cache: false,
            });
        }
        self.usage(job, pair, 0, plan.reads_row(pair.i, pair.j))
    }

    /// The move usage of a side after a battle, from the cache when an earlier scenario of the pair ended with the
    /// same stat stages. A `snapshot` of the side reads the state that the computation leaves, so it needs one.
    #[inline(always)]
    fn usage(
        &mut self,
        job: &Job,
        pair: &mut Pair,
        side: usize,
        snapshot: bool,
    ) -> Result<SideUsage, Error> {
        let (own, other) = if side == 0 {
            (pair.i, pair.t)
        } else {
            (pair.t, pair.i)
        };
        let can_cache = pair.reusable[side] && !snapshot;
        let stages = (self.list[own].stat_buffs[0], self.list[other].stat_buffs[1]);
        if can_cache
            && let Some((cached, no_extra)) = pair.cached[side]
            && cached == stages
        {
            return Ok(SideUsage {
                no_extra,
                from_cache: true,
            });
        }
        if stages != (0, 0) {
            pair.reset_clean[side] = false;
        }
        let (b, list, scratch) = (&self.battle, &mut self.list, &mut self.scratch);
        let unique = job.reuse[own].unique_pools;
        side_usage(b, list, (own, other), side, unique, scratch)?;
        let no_extra = scratch.no_extra[side];
        if can_cache {
            pair.cached[side] = Some((stages, no_extra));
            scratch.cached[side].clone_from(&scratch.aligned[side]);
        }
        Ok(SideUsage {
            no_extra,
            from_cache: false,
        })
    }

    /// The snapshots that the plan asks for after the cell of a pair; `next` is the next request of the row.
    #[inline(always)]
    fn take_snapshots(&self, plan: &Plan, pair: &Pair, next: &mut usize, out: &mut RowOut<'gm>) {
        let requests = &plan.requests[pair.i];
        while let Some(q) = requests.get(*next)
            && q.j == pair.j
        {
            let x = match q.side {
                Side::Row => pair.i,
                Side::Target => pair.t,
            };
            out.snaps.push((q.need, Snapshot::of(&self.list[x])));
            *next += 1;
        }
    }
}

/// The ranking on `workers` threads. One worker is the calling thread.
pub(super) fn rank<'gm>(
    ranker: &Ranker<'gm, '_, '_>,
    workers: usize,
    opt: RunOptions,
    observer: Option<&dyn RunObserver>,
) -> Result<RunResult<'gm>, Error> {
    let setup = ranker.setup;
    let shape = &ranker.shape;
    let n = shape.rows();
    let job = Job {
        shape,
        reuse: ranker.list.iter().map(Reuse::of).collect(),
        plans: setup
            .scenarios
            .iter()
            .map(|sc| Plan::new(shape, sc))
            .collect(),
        scenarios: &setup.scenarios,
        mode: setup.mode,
    };

    let all = 0..job.plans.len();
    let arena = setup.arena();
    if ranker.list.iter().any(|p| starts_outside_pools(p, &arena)) {
        return in_order(ranker, &job, all.map(|k| k..k + 1), opt, workers, observer);
    }
    if workers <= 1 {
        return in_order(ranker, &job, std::iter::once(all), opt, 1, observer);
    }

    let next = AtomicUsize::new(0);
    thread::scope(|s| {
        let (tx, rx) = mpsc::channel();
        let handles: Vec<_> = (0..workers.min(n))
            .map(|_| {
                let (tx, job, next) = (tx.clone(), &job, &next);
                s.spawn(move || {
                    let mut w = Worker::new(ranker);
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n || check_canceled(observer).is_err() {
                            break;
                        }
                        let outs = w.row(job, i, 0..job.plans.len());
                        if tx.send((i, outs)).is_err() {
                            break;
                        }
                    }
                    w.played
                })
            })
            .collect();
        drop(tx);
        let mut res = commit_parallel(ranker, &job.plans, rx, opt, workers, observer)?;
        res.real_cells = handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .sum();
        Ok(res)
    })
}

/// The ranking on the calling thread: the rows in list order for each group of scenarios. The scoring has `threads`
/// threads.
fn in_order<'gm>(
    ranker: &Ranker<'gm, '_, '_>,
    job: &Job,
    groups: impl Iterator<Item = Range<usize>>,
    opt: RunOptions,
    threads: usize,
    observer: Option<&dyn RunObserver>,
) -> Result<RunResult<'gm>, Error> {
    let mut w = Worker::new(ranker);
    let mut committer = Committer::new(ranker, &job.plans);
    for group in groups {
        for i in 0..job.shape.rows() {
            check_canceled(observer)?;
            let outs = w.row(job, i, group.clone());
            committer.commit_row(i, group.start, outs, observer)?;
        }
    }
    let mut res = committer.finish(ranker, opt, threads, observer)?;
    res.real_cells = w.played;
    Ok(res)
}

/// Commits the rows of the workers in list order.
fn commit_parallel<'gm>(
    ranker: &Ranker<'gm, '_, '_>,
    plans: &[Plan],
    rx: Receiver<(usize, Vec<RowOut<'gm>>)>,
    opt: RunOptions,
    workers: usize,
    observer: Option<&dyn RunObserver>,
) -> Result<RunResult<'gm>, Error> {
    let n = ranker.shape.rows();
    let mut inbox: Vec<Option<Vec<RowOut<'gm>>>> = (0..n).map(|_| None).collect();
    let mut committer = Committer::new(ranker, plans);
    for i in 0..n {
        while inbox[i].is_none() {
            check_canceled(observer)?;
            // The workers stop early only when the observer canceled the run, also if it answers differently now.
            let (v, outs) = rx.recv().map_err(|_| Error::Canceled)?;
            inbox[v] = Some(outs);
        }
        let outs = inbox[i].take().expect("the row was received");
        committer.commit_row(i, 0, outs, observer)?;
    }
    committer.finish(ranker, opt, workers, observer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ranker::commit::Recorded;

    /// A row Pokemon without the extra charged moves that its pool needs stops the worker before it records
    /// the usage of the target. The commit must get the cell (and report the error), not read that usage.
    #[test]
    fn recorded_cell_after_a_row_side_without_extra_moves() {
        let shape = Shape::for_test(&["a", "b"], &[2, 2], vec![0, 1]);
        assert!(shape.mirrored(true, 1, 0), "row b reuses the cell of row a");
        let ratings = Ratings {
            rating: 600,
            adj: 600.0,
            op: 400,
            adj_op: 400.0,
        };
        let mut out = RowOut {
            ratings: vec![ratings],
            no_extra: vec![[true, false]],
            stops: true,
            ..RowOut::default()
        };
        let mut cells = Recorded::new(&shape, true, &mut out);
        let cell = cells.next(0, 1).expect("the cell that the worker played");
        assert_eq!(cell.ratings, ratings);
        assert_eq!(cell.no_extra, [true, false]);
        assert!(cell.usage[0].is_empty() && cell.usage[1].is_empty());
    }
}
