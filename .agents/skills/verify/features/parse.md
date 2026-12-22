# Load game data

Load the PvPoke game master and select a cup and scenario.

## Sub-features

- `parse-data` checks the file identity and species and move counts.
- `parse-cup` finds the open cup and the shieldless scenario.

## How to get to it (user POV)

Run `cargo run --locked --example battle`. The example calls `GameMaster::parse` with `Rules::PvPoke` and `cup_by_name`.

## Driving it with scripts/verify.sh

Preconditions: The doctor check passes.

- Run `scripts/verify.sh`. Compare the first line of `stdout` with the counts from the doctor check.
- The example prints that line only after it finds `all` and `closers`.

## Gotchas

The example embeds the file at build time. Rebuild after a data update.
