# Start a battle with less HP

Start a battle with a part of the maximum HP.

## Sub-features

- `start-hp-set` sets the start HP to a fraction, at least 1 HP.
- `start-hp-read` gives the HP at a fraction without a minimum.

## How to get to it (user POV)

- Call `pokemon::set_start_hp_fraction` before `Battle::set_new_pokemon`.
- Call `pokemon::start_hp_at` to read the value only.

## Driving it with drive-api.sh

Preconditions: The doctor check passes.

- **Set the fractions.** Run `.agents/skills/verify/drive-api.sh`. In `shared.txt`, the fractions 0 and 0.001 give 1 HP,
  0.5 gives half of the maximum HP and 1 gives the maximum HP.
- **Read the zero case.** In `shared.txt`, `start_hp_at 0.001` is 0 and `set_start_hp 0 is full HP` is the maximum HP.
- **Start the battle.** In `shared.txt`, `battle start HP` is 1 and the opponent in slot 1 wins.

## Gotchas

`Pokemon::set_start_hp` reads 0 as full HP. Do not give it the 0 of `start_hp_at` for a Pokémon that is almost out of HP.
