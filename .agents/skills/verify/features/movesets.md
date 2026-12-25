# Select a moveset and play the battle

Give two Pokémon their fast move and charged moves with one call, then simulate the battle.

## Sub-features

- `moveset-select` selects the fast move and the charged moves of one moveset.
- `moveset-battle` gives the winner, HP, energy, ratings and turns of the battle with these moves.

## How to get to it (user POV)

- Call `pokemon::select_moveset`, then `Battle::set_new_pokemon` and `Battle::simulate`.
- Call `pokemon::select_move` one time for each slot. The result is the same.

## Driving it with drive-api.sh

Preconditions: The doctor check passes. The Great League ranking of PvPoke has at least 80 species.

- **Play the battles.** Run `.agents/skills/verify/drive-api.sh`. `shared.txt` shows `19200 battles`: the first 80
  species against each other with 0, 1 and 2 shields. `head/shared-battles.txt` has one line for each battle.
- **Compare the two ways.** `trace` shows a `cmp` of `head/battles.txt` (`select_move`) with `head/shared-battles.txt`
  (`select_moveset`) and no difference.
- **Compare with an old commit.** Run `.agents/skills/verify/drive-api.sh --base <commit>`. `trace` shows the
  `diff -rq` of the two result directories and no difference. `battles.txt` is in both.

## Gotchas

- `select_moveset` does not run `reset_moves`. `Battle::set_new_pokemon` does.
- A list with one charged move clears the second slot. `None` keeps the charged moves.
- The published moveset can have a third charged move. This check uses the first two.
