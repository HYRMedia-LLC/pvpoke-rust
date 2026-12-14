# Public API checks

Follow [Verify pvpoke-rust](../SKILL.md) to build and run the [battle example](../../../../examples/battle.rs).
It uses the two fictional species in [gamemaster.json](../../../../examples/gamemaster.json).
Use one run for all checks.

1. [Load game data](parse.md) checks the species, moves, and cup.
2. [Simulate a battle](battle.md) checks the winner and remaining HP.
3. [Rank a cup](rank.md) checks both entries and their order.

Report each failed or skipped check with its ID, the command, and the reason.
Keep the evidence directory after cleanup.
