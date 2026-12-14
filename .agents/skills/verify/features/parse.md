# Load game data

A caller gives the library JSON bytes and looks up a cup by name.

## Sub-features

- `parse-data` loads the species and moves.
- `parse-cup` finds the garden cup.

## How to get to it (user POV)

Call `GameMaster::parse` with the example bytes. Call `cup_by_name("garden")` on the result.

## Driving it with the battle example

Preconditions:

- Build the example with the supplied JSON and pass Doctor.

- **Load the cup.** Run `"$exe"` in the Drive step. The first line reads `Loaded 2 species and 5 moves` after the cup lookup succeeds.

## Gotchas

The compiler embeds the JSON. Rebuild after each data change.
The fifth move, `YAWN`, supplies a baseline for the ranker. Neither species uses it in battle.
