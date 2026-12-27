# Rank a cup

Rank the Pokémon of a cup in the five scenarios, and write the seven ranking files.

## Sub-features

- `rank-closers` ranks Venusaur and Charizard with no shields or initial energy.
- `rank-cup` ranks each format that has published rankings, and one custom cup.
- `rank-parity` gives the rows and values that PvPoke's JavaScript writes.
- `rank-base` gives the bytes that an older commit of this library writes.

## How to get to it (user POV)

- Run `cargo run --locked --example battle`. The example calls `ranker::run` with the two species and the `closers`
  scenario.
- Call `ranker::sources_config` with a reader of PvPoke's data directory, then `ranker::pipeline` and `ranker::encode`.
- Call `ranker::custom_config` for a custom cup.

## Driving it with scripts/verify.sh and drive-api.sh

Preconditions: The game master contains `YAWN` for move selection. For the cups, Node.js is installed and GitHub is
reachable.

- **Rank the pair.** Run `scripts/verify.sh`. The last two lines of `stdout` are `closers #1 Charizard (591)` and
  `closers #2 Venusaur (408)`.
- **Rank the cups.** Run `.agents/skills/verify/drive-api.sh`. `engine.txt` has one line for each format with the numbers
  of species and battles. The files are in `head/rankings/`.
- **Compare with PvPoke.** The driver runs PvPoke's `Ranker.js` and `RankerOverall.js` for `fantasy/1500` and
  `little/500`. `trace` shows a `cmp` of each file and no difference. Give other formats as arguments, for example
  `.agents/skills/verify/drive-api.sh willpower/1500`.
- **Compare with an old commit.** Run `.agents/skills/verify/drive-api.sh --base origin/main` for a change that must not
  change a ranking. `trace` shows the `diff -rq` of the two result directories and no difference.

## Gotchas

- The two ratings apply only to this pair. Use an empty ranking in force mode to play battles.
  Automatic mode skips battles.
- The published ranking files are the input of a run, not its expected result. PvPoke made them with older data.
- `--base` needs a commit from `58af071` or later. The `custom_config` of older commits has no `mega` argument, so the
  program does not build.
- An intended engine change makes the `--base` comparison fail. Compare with the JavaScript in that case.
- The library writes a whole move usage as `11127.0` and PvPoke writes `11127`. The driver writes the files of the
  library again with Node.js before the comparison. A byte comparison without this step fails.
- JavaScript is much slower than the library. A small cup takes seconds, and an open league takes much longer.
