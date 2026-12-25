# Rank the IVs of a species

Get the CP, the stats and the best IV spreads of a species below a CP limit, in PvPoke's order.

## Sub-features

- `iv-rank` gives the best spreads by stat product. Of two spreads with equal stats, the higher HP IV is first.
- `iv-search` gives the highest level of one spread or of all 4096 spreads.
- `iv-cp` gives the CP and the stats of base stats, IVs and a CP multiplier.

## How to get to it (user POV)

- Call `pokemon::generate_iv_combinations` with a `Pokemon`.
- Call `pokemon::iv_spreads` with `pokemon::highest_level`, or `pokemon::for_each_highest_level`, with base stats.
- Call `pokemon::cp_at` and `pokemon::stats_at` for one level.

## Driving it with drive-api.sh

Preconditions: The doctor check passes. Node.js is installed and GitHub is reachable.

- **Rank the spreads.** Run `.agents/skills/verify/drive-api.sh`. In `shared.txt`, `medicham rank 1` is level 50 with
  5/15/15 and `medicham rank 2` is 5/15/14. The program also compares `for_each_highest_level` with `highest_level` for
  each of the 4096 spreads.
- **Read a low CP.** In `shared.txt`, `magikarp level 1` has `cp_at 2` and `CP 10`. The program compares `cp_at` with
  the CP of a `Pokemon` for all species at levels 1, 1.5, 2 and 5.
- **Compare with PvPoke.** `head/ivs-1500.txt` has the best three spreads of each species at CP 1500, and
  `head/level-1.txt` has its CP at level 1. `trace` shows a `cmp` of each file with the file in `js/` and no difference.

## Gotchas

- `cp_at` has no minimum. Add `.max(10)` to show the CP of the game. `stats_at` has the minimum of 10 HP.
- `IvCombination::hp` has no minimum of 10 HP.
- The IV floor of a legendary species applies to `generate_iv_combinations` only. `iv_spreads` takes the floor from the
  caller.
