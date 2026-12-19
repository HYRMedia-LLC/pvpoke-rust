//! Play each scenario in row order. Preserve the battle state for the next scenario.

use super::rows::{CellScratch, Cells, Commit, Row, Shape};
use super::score::{self, Board};
use super::{Error, Lists, Matrix, RunOptions, RunResult, Setup};

pub(super) fn rank<'gm>(
    setup: &Setup,
    Lists { mut list, targets }: Lists<'gm>,
    opt: RunOptions,
    workers: usize,
) -> Result<RunResult<'gm>, Error> {
    let shape = Shape::new(&list, targets);
    let weights: Vec<_> = shape
        .targets
        .iter()
        .map(|&t| list[t].weight_modifier)
        .collect();
    let board = Board {
        rows: list.len(),
        workers,
        targets: &shape.targets,
        weights: &weights,
    };
    let mut battle = setup.battle();
    let mut scratch = CellScratch::default();
    let mut result = RunResult::default();
    for scenario in &setup.scenarios {
        let mut cells = Cells {
            battle: &mut battle,
            list: &mut list,
            scenario,
            mode: setup.mode,
            scratch: &mut scratch,
        };
        let mut commit = Commit::new(&shape, scenario);
        if workers > 1 {
            super::parallel::play(setup, &shape, &mut cells, &mut commit, workers)?;
        } else {
            for _ in 0..shape.rows() {
                commit.row(&mut cells, &mut Default::default())?;
            }
        }
        result.real_cells += commit.played;
        // Scoring reorders the matches. Keep the matrix in target order.
        let matrix = opt.matrix.then(|| matrix(&shape, &commit.rows));
        let mut ranked = score::finish(setup, &board, &list, commit.rows, scenario)?;
        ranked.matrix = matrix;
        result.scenarios.push(ranked);
    }
    Ok(result)
}

fn matrix(shape: &Shape, rows: &[Row]) -> Matrix {
    Matrix {
        rows: shape.ids.clone(),
        cols: shape
            .targets
            .iter()
            .map(|&t| shape.ids[t].clone())
            .collect(),
        ratings: rows
            .iter()
            .map(|r| r.matches.iter().map(|m| m.rating).collect())
            .collect(),
    }
}
