---
name: verify
description: Verify the public Rust API after parser, battle or ranking changes.
---

# Verify pvpoke-rust

Run [scripts/verify.sh](../../../scripts/verify.sh) from the repository root.
It runs the tests, builds the [example](../../../examples/battle.rs) and checks it in an empty directory.

Use the [feature map](features/README.md) to diagnose failures. Report the failed or skipped IDs, command and cause.
The script prints the evidence directory. Keep it after failures. Check `tests` and `build.log` first, then `trace`, `stdout`, `exit` and `files`.
Inspect unexpected writes in `run/` before retrying.
