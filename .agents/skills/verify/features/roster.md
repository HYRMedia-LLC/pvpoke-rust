# Check cup eligibility

Get the list of the species that can enter a cup, and the reasons that keep a species out.

## Sub-features

- `roster-list` gives the same list as PvPoke for each format with published rankings.
- `roster-reasons` gives every rule that keeps a species out.
- `roster-open` keeps the standard Swalot in the open cup and excludes the EUIC entry.
- `roster-euic` includes the EUIC entry in its own cup.

## How to get to it (user POV)

- Call `roster::filtered_list` with the filters of a cup, or `ranker::pokemon_list` with a `Config`.
- Call `roster::exclusions` with the same arguments and one species ID.

## Driving it with drive-api.sh and scripts/verify.sh

Preconditions: The game master contains the EUIC cup and both Swalot entries.

- **Read the reasons.** Run `.agents/skills/verify/drive-api.sh`. In `shared.txt`, `mewtwo` has `LeagueBan` in
  `all/1500`, `medicham` has `Filters` in `fantasy/1500` (the wrong type), `steelix` has no reason, and a Shadow Pokémon
  has `ShadowLevel` in `little/500`.
- **Compare the reasons with the list.** `shared.txt` has one line for each format with the counts. The program stops if a
  listed species has a reason or if a species that is not in the list has none.
- **Compare with PvPoke.** `trace` shows a `cmp` of `js/rosters.txt` with `head/rosters.txt` and no difference.
- **Check the EUIC entry.** Run `scripts/verify.sh`. Find `euic_duplicate_is_limited_to_its_cup ... ok` in `tests`.
  To isolate a failure, run `cargo test --locked --test gamemaster`.
  The [test](../../../../tests/gamemaster.rs) checks both lists by species ID.

## Gotchas

- Both Swalot entries have the same display name. If PvPoke removes the cup, report the missing precondition.
- No rule has the name "above the CP limit". A species gets a lower level to stay below the limit. Only a Shadow Pokémon
  below level 8 at CP 500 is too strong (`ShadowLevel`). `StatProduct` is the opposite: the species is too weak.
