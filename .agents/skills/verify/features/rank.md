# Rank Venusaur and Charizard

Compare the two Pokémon with no shields or initial energy.

## Sub-features

- `rank-closers` checks the order and both ratings.

## How to get to it (user POV)

Run `cargo run --locked --example battle`. The example calls `ranker::run` with the two species and the `closers` scenario.
Large cups can rank independent matchups in parallel. Measure ranking time with `cargo run --locked --release --example benchmark` (`examples/benchmark.rs`).

## Driving it with scripts/verify.sh

Preconditions: The battle finishes and the game master contains `YAWN` for move selection.

- Run `scripts/verify.sh`. Check the last two lines of `stdout`.
- Require `closers #1 Charizard (591)` followed by `closers #2 Venusaur (408)`.

## Gotchas

The ratings apply only to this pair. Use an empty ranking in force mode to play battles.
Automatic mode skips battles.
