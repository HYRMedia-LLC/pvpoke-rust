# Update the game master

Copy the upstream game master and record its source without changing the file contents.

## Sub-features

- `sync-pin` updates to the recorded commit and repeats the command.
- `sync-rollback` rejects a move to an older commit.
- `sync-head` checks the default upstream branch.

## How to get to it (user POV)

Run `scripts/sync-gamemaster.sh` for master. Supply a full commit SHA to select a revision.
The [scheduled workflow](../../../../.github/workflows/gamemaster-sync.yml) runs the same command.

## Driving it with verify-sync.sh

Preconditions: GitHub is reachable and the recorded data follows the original JavaScript revision.

- Run `.agents/skills/verify/verify-sync.sh`. Compare the source commits in `before.json` and `after.json`.
- Check `trace` for the update, the unchanged repeat and the byte comparisons after the rejected rollback.
- Check `rollback` for the refusal and `exit` for 0. The default run starts from the older data again.
  The driver compares the file and `master.json` with the commit and blob from an independent upstream checkout.

## Gotchas

If master advances between downloads, rerun the check to compare the same revision.
The local run cannot prove GitHub permissions, scheduling or pull request creation.
