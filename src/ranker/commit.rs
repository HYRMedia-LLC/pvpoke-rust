//! The commit of a run: the rows of every scenario in the reference order, then the scoring of each scenario.

use super::plan::{Need, Plan};
use super::rows::{Add, Cell, Commit, Ratings, Readout, Row, Shape};
use super::score::{self, Board};
use super::{
    Error, Lists, Matrix, RunObserver, RunOptions, RunResult, ScenarioResult, Setup, check_canceled,
};
use crate::gamemaster::Scenario;
use crate::pokemon::Pokemon;

/// The ranker of a run: its list and the shape of its matchups.
pub(super) struct Ranker<'gm, 's, 'c> {
    pub setup: &'s Setup<'c>,
    pub list: Vec<Pokemon<'gm>>,
    pub shape: Shape,
}

impl<'gm, 's, 'c> Ranker<'gm, 's, 'c> {
    pub fn new(setup: &'s Setup<'c>, lists: Lists<'gm>) -> Self {
        let shape = Shape::new(&lists.list, lists.targets);
        Ranker {
            setup,
            list: lists.list,
            shape,
        }
    }

    /// The scoring and the file of a scenario from its committed rows and the readouts of every list Pokemon
    /// after its matchups, the work of each row on `threads` threads.
    pub fn finish(
        &self,
        sc: &Scenario,
        rows: Vec<Row>,
        reads: &[Readout],
        opt: RunOptions,
        threads: usize,
    ) -> Result<ScenarioResult<'gm>, Error> {
        let matrix = opt.matrix.then(|| self.matrix(&rows));
        let weights: Vec<f64> = self
            .shape
            .targets
            .iter()
            .map(|&t| self.list[t].weight_modifier)
            .collect();
        let board = Board {
            rows: self.list.len(),
            targets: &self.shape.targets,
            weights: &weights,
        };
        let mut res = score::finish(self.setup, &board, &self.list, rows, reads, sc, threads)?;
        res.matrix = matrix;
        Ok(res)
    }

    /// The rating matrix of the rows: list order against target order.
    fn matrix(&self, rows: &[Row]) -> Matrix {
        Matrix {
            rows: self.shape.ids.clone(),
            cols: self
                .shape
                .targets
                .iter()
                .map(|&t| self.shape.ids[t].clone())
                .collect(),
            ratings: rows
                .iter()
                .map(|r| r.matches.iter().map(|m| m.rating).collect())
                .collect(),
        }
    }
}

/// The state of a list Pokemon that the readouts need: the species name and the readout of the final pass.
#[derive(Clone)]
pub(super) struct Snapshot<'gm> {
    pub species_name: String,
    pub read: Readout<'gm>,
}

impl<'gm> Snapshot<'gm> {
    pub fn of(p: &Pokemon<'gm>) -> Snapshot<'gm> {
        Snapshot {
            species_name: p.species_name.to_string(),
            read: Readout::of(p),
        }
    }
}

/// What a worker gives for one row of one scenario: its real cells in target order, and its snapshots.
#[derive(Default)]
pub(super) struct RowOut<'gm> {
    pub ratings: Vec<Ratings>,
    pub no_extra: Vec<[bool; 2]>,
    /// The aligned usage of the row Pokemon in each real cell.
    pub mine: Vec<Add>,
    /// The aligned usage of the target in each real cell that a later row reuses.
    pub theirs: Vec<Add>,
    /// The error of the battle after the cells above.
    pub error: Option<Error>,
    /// Whether the commit stops in this row: an error, or a usage without the extra charged moves it needs.
    pub stops: bool,
    pub snaps: Vec<(Need, Snapshot<'gm>)>,
}

/// The cells of a row that a worker played, as the commit reads them.
pub(super) struct Recorded<'a, 'gm> {
    shape: &'a Shape,
    symmetric: bool,
    out: &'a mut RowOut<'gm>,
    /// The next real cell, and where its usage starts in `mine` and in `theirs`.
    cell: usize,
    mine: usize,
    theirs: usize,
}

impl<'a, 'gm> Recorded<'a, 'gm> {
    pub fn new(shape: &'a Shape, symmetric: bool, out: &'a mut RowOut<'gm>) -> Recorded<'a, 'gm> {
        Recorded {
            shape,
            symmetric,
            out,
            cell: 0,
            mine: 0,
            theirs: 0,
        }
    }

    /// The next real cell of row i, against list Pokemon t.
    pub fn next(&mut self, i: usize, t: usize) -> Result<Cell<'_>, Error> {
        let k = self.cell;
        if k == self.out.ratings.len() {
            return Err(self
                .out
                .error
                .take()
                .expect("a worker plays every real cell of a row without an error"));
        }
        self.cell += 1;
        let no_extra = self.out.no_extra[k];
        let mine = advance(&mut self.mine, self.shape.pool(i), !no_extra[0]);
        let reused = self.shape.mirrored(self.symmetric, t, i) && !no_extra[0] && !no_extra[1];
        let theirs = advance(&mut self.theirs, self.shape.pool(t), reused);
        Ok(Cell {
            ratings: self.out.ratings[k],
            usage: [&self.out.mine[mine], &self.out.theirs[theirs]],
            no_extra,
        })
    }
}

/// The range of `len` values at `*at` when `read`, else an empty range; `*at` moves past the range.
fn advance(at: &mut usize, len: usize, read: bool) -> std::ops::Range<usize> {
    let start = *at;
    if read {
        *at += len;
    }
    start..*at
}

/// Commits the rows of all scenarios as they arrive in order. The result and the error are the ones of a run that
/// plays the scenarios one after the other.
pub(super) struct Committer<'s, 'gm> {
    shape: &'s Shape,
    plans: &'s [Plan],
    scenarios: &'s [Scenario],
    commits: Vec<Commit<'s>>,
    starts: Vec<Vec<Option<String>>>,
    lasts: Vec<Vec<Option<Snapshot<'gm>>>>,
    errors: Vec<Option<Error>>,
    init: Vec<Snapshot<'gm>>,
}

impl<'s, 'gm> Committer<'s, 'gm> {
    pub fn new(ranker: &'s Ranker<'gm, '_, '_>, plans: &'s [Plan]) -> Self {
        let shape = &ranker.shape;
        let n = shape.rows();
        let s_len = plans.len();
        let scenarios = &ranker.setup.scenarios;
        Self {
            shape,
            plans,
            scenarios,
            commits: scenarios.iter().map(|sc| Commit::new(shape, sc)).collect(),
            starts: (0..s_len).map(|_| vec![None; n]).collect(),
            lasts: (0..s_len).map(|_| vec![None; n]).collect(),
            errors: (0..s_len).map(|_| None).collect(),
            init: ranker.list.iter().map(Snapshot::of).collect(),
        }
    }

    /// Commits row `i` of the scenarios from `first`. The scenarios before `first` are complete, so an error in it is
    /// the error of the run.
    pub fn commit_row(
        &mut self,
        i: usize,
        first: usize,
        mut outs: Vec<RowOut<'gm>>,
        observer: Option<&dyn RunObserver>,
    ) -> Result<(), Error> {
        let n = self.shape.rows();
        for (k, out) in (first..).zip(&mut outs) {
            if self.errors[k].is_some() {
                continue;
            }
            let mut cells = Recorded::new(self.shape, self.plans[k].symmetric, out);
            if let Err(e) = self.commits[k].row(String::new(), &mut cells) {
                if k == first {
                    return Err(e);
                }
                self.errors[k] = Some(e);
                continue;
            }
            if let Some(o) = observer {
                o.progress(&self.scenarios[k].slug, i + 1, n);
            }
            for (need, snap) in std::mem::take(&mut out.snaps) {
                match need {
                    Need::RowStart(x) => self.starts[k][x] = Some(snap.species_name),
                    Need::Last(x) => self.lasts[k][x] = Some(snap),
                }
            }
        }
        Ok(())
    }

    pub fn finish(
        mut self,
        ranker: &Ranker<'gm, '_, '_>,
        opt: RunOptions,
        threads: usize,
        observer: Option<&dyn RunObserver>,
    ) -> Result<RunResult<'gm>, Error> {
        for err in &mut self.errors {
            if let Some(e) = err.take() {
                return Err(e);
            }
        }
        let mut cur = self.init;
        let mut res = RunResult::default();
        for (k, (commit, (start, last))) in self
            .commits
            .into_iter()
            .zip(self.starts.into_iter().zip(self.lasts))
            .enumerate()
        {
            check_canceled(observer)?;
            let mut rows = commit.rows;
            for (i, (row, st)) in rows.iter_mut().zip(start).enumerate() {
                row.species_name = st.unwrap_or_else(|| cur[i].species_name.clone());
            }
            for (c, l) in cur.iter_mut().zip(last) {
                if let Some(s) = l {
                    *c = s;
                }
            }
            let reads: Vec<Readout<'gm>> = cur.iter().map(|s| s.read.clone()).collect();
            res.scenarios
                .push(ranker.finish(&self.scenarios[k], rows, &reads, opt, threads)?);
        }
        Ok(res)
    }
}
