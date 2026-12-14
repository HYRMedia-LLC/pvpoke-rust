# Rank a cup

A caller can read one ordered list of species and ratings for each scenario.

## Sub-features

- `rank-closers` checks both entries in the garden cup with no shields.

## How to get to it (user POV)

Use `Config::new` with the garden cup and a CP limit of 1500.
Set `ranking_data` to `Some(Vec::new())`. Call `ranker::run` with `RunOptions::default()`.

## Driving it with the battle example

Preconditions:

- Keep the `closers` scenario and the `YAWN` move in the example data.

- **Rank the cup.** Run `"$exe"` in the Drive step. Expect `closers #1 Cinderkin (644)` followed by `closers #2 Bramblebud (355)`. Require exit code zero.

## Gotchas

An empty ranking lets the ranker choose moves. Missing ranking data gives an error.
The automatic mode skips battles and cannot verify battle ratings.
