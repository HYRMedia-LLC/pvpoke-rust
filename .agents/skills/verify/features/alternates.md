# See what can change a matchup

Play one matchup with each moveset and each bait mode of both Pokémon.

## Sub-features

- `alternates-cross` plays each moveset of one side with each one of the other and all baits.
- `alternates-alone` gives each moveset the rating of the same battle alone.
- `alternates-limit` keeps the number of battles in the limit of the caller.

## How to get to it (user POV)

- Call `alternates::run` with two prepared Pokémon, a limit and a rating formula.
- Call `alternates::movesets` to list the movesets only.

## Driving it with drive-api.sh

Preconditions: The doctor check passes.

- **Cross the movesets.** Run `.agents/skills/verify/drive-api.sh`. In `shared.txt`, `crossed battles` is the product of
  both moveset counts and 9.
- **Play a row alone.** In `shared.txt`, each `the battle alone` is the rating of the `first row` before it.
- **Go over the limit.** In `shared.txt`, `smeargle rows` is 1, `mew rows` is the number of its movesets and
  `in the limit` is true.

## Gotchas

Give `run` Pokémon that did not play a battle. A battle can change the form and the moves of a Pokémon.
