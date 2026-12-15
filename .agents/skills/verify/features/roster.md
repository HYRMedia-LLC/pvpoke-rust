# Check cup eligibility

Keep the extra EUIC entry for Swalot in its own cup.

## Sub-features

- `roster-open` keeps the standard Swalot and excludes the EUIC entry.
- `roster-euic` includes the EUIC entry.

## How to get to it (user POV)

Call `ranker::pokemon_list` with a 1500 CP limit for `all` and `euic2027`.

## Driving it with scripts/verify.sh

Preconditions: The game master contains the EUIC cup and both Swalot entries.

- Run `scripts/verify.sh`. Find `euic_duplicate_is_limited_to_its_cup ... ok` in `tests`.
- To isolate a failure, run `cargo test --locked --test gamemaster`.
  The [test](../../../../tests/gamemaster.rs) checks both lists by species ID.

## Gotchas

Both entries have the same display name. If PvPoke removes the cup, report the missing precondition.
