# Rank Venusaur and Charizard

Compare the two Pokémon with no shields or initial energy.

## Sub-features

- `rank-closers` checks the order and both ratings.
- `rank-species` keeps only the requested species, in cup order.
- `rank-parallel` matches serial battles and scores when independent rows run in parallel.

## How to get to it (user POV)

Run `cargo run --locked --example battle`. The example calls `ranker::run` with the two species and the `closers` scenario.
`Config::species` builds the roster and selects moves only for those IDs.
Large cups use extra workers once the row-by-target cell count reaches 4096.
Time a cup with `cargo run --locked --release --example benchmark`.

## Driving it with scripts/verify.sh

Preconditions: The battle finishes and the game master contains `YAWN` for move selection.

- Run `scripts/verify.sh`. Check the last two lines of `stdout`.
- Require `closers #1 Charizard (591)` followed by `closers #2 Venusaur (408)`.
- Find `species_selection_precedes_move_selection_and_keeps_cup_order ... ok` in `tests`.
- Find `parallel_rows_match_the_serial_battles_and_scores ... ok` and `public_run_matches_serial_across_the_parallel_threshold ... ok` in `tests`.

## Gotchas

The ratings apply only to this pair. Use an empty ranking in force mode to play battles.
Automatic mode skips battles.
Form-changing and move-changing battles stay in order. Independent battles can run in parallel.
