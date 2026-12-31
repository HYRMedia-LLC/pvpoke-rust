# Verification map

This map is the source for the checks of the behavior that a user of the library sees.
Follow the [driver](../SKILL.md) from the repository root. Start with the doctor check.

## Features

Driven by `scripts/verify.sh`:

1. [Load game data](parse.md)
2. [Resolve a battle](battle.md)

Driven by `scripts/verify.sh` and `drive-api.sh`:

3. [Rank a cup](rank.md)
4. [Check cup eligibility](roster.md)

Driven by `drive-api.sh`:

5. [Rank the IVs of a species](ivs.md)
6. [Select a moveset and play the battle](movesets.md)
7. [Start a battle with less HP](start-hp.md)
8. [Read the ranking files](ranking-files.md)
9. [Sort scores with NaN](order.md)
10. [Check a team against the rules of a cup](team-rules.md)
11. [See what can change a matchup](alternates.md)

Driven by `verify-sync.sh`:

12. [Update the game master](sync.md)

## Baseline preconditions

- The doctor check passes: `data/gamemaster.json` is the file of the commit in `data/SOURCE.json`.
- For `drive-api.sh`, `node` is on `PATH` and GitHub is reachable.

## Proof and skip reporting

- Use the recorded commands, output, exit codes and file changes as proof. Record the feature ID with each file.
- A failed build, test or value stops the script and prevents later steps. Report those steps as skipped.
- Do not report a skipped feature as verified through a different one.
- Keep each run's evidence separate.

## Feature entry contract

Each file has an H1 title, one paragraph on the behavior and four H2 sections in this order: `Sub-features`,
`How to get to it (user POV)`, `Driving it with <harness>` (it starts with `Preconditions:`) and `Gotchas`.
Name only public functions, commands and observable results.
