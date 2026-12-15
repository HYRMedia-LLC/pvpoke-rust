---
name: verify
description: Verify the pvpoke-rust public Rust API and game master sync after data, roster, battle or ranking changes.
---

# Verify pvpoke-rust

## Launch

Run commands at the repository root with Git, Bash, jq and the [Rust toolchain](../../../rust-toolchain.toml).
Run `scripts/verify.sh` to test the library and build the [battle example](../../../examples/battle.rs).
Cargo can download dependencies on the first build. The binary embeds the game master.
It starts in an empty directory and exits after the ranking. The `Loaded` line confirms that the data is usable.

## Doctor

Run `scripts/verify.sh --doctor` first and after a failure.
This read-only check must print the path to this checkout's battle example, the Git blob ID and the data counts.
If it fails, check the [source record](../../../data/SOURCE.json) and Cargo manifest.

## Drive

Use the [feature map](features/README.md). One `scripts/verify.sh` run covers the four Rust features.
For sync changes, also run `.agents/skills/verify/verify-sync.sh`. This requires access to GitHub.
Both checks use separate directories for each run. Keep the source files unchanged during a run.

## Evidence

Each script prints its evidence directory under the Git directory.
For the API, keep `SOURCE.json`, `tests`, `build.log`, `trace`, `stdout`, `exit` and `files`.
Require exit 0, the expected output and an empty file list. Inspect unexpected writes in `run/`.
For sync, keep `before.json`, `after.json`, `master.json`, `rollback`, `trace` and `exit`.
Use real upstream data and the public API. Record the command, result and evidence path.
Report each failed or skipped feature ID and its cause.

## Cleanup

Both scripts remove their scratch files on exit. No server stays active.
Check that the evidence remains and that the temporary `target/` and `work/` directories are gone.
Keep any unexpected files for diagnosis.

## Helpers

- [scripts/verify.sh](../../../scripts/verify.sh) runs the API checks.
- [verify-sync.sh](verify-sync.sh) runs the sync command in a disposable copy. It does not push a branch or open a pull request.
