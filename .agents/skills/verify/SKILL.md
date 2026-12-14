---
name: verify
description: Verify the pvpoke-rust library through its public Rust API after changes to game data parsing, battles, or rankings.
---

# Verify pvpoke-rust

Read the [feature map](features/README.md). Run each step in the same shell at the repository root.
If a step fails, keep its log and run Cleanup before you retry.

## Launch

Build the example with Cargo. Each run gets a separate build and an empty working directory.
The executable includes the synthetic game data. It needs no server, account, or data download.

```sh
proof=$(mktemp -d "$(git rev-parse --absolute-git-dir)/verify.XXXXXX")
mkdir "$proof/run"
exe="$proof/target/debug/examples/battle"
(set -x; cargo build --locked --example battle --target-dir "$proof/target") >"$proof/build.log" 2>&1
```

## Doctor

Check the new executable and the working directory. If this check fails, read `$proof/build.log`.

```sh
test -x "$exe" && test -z "$(ls -A "$proof/run")"
```

## Drive

Run the example once for all three features. It calls the library directly.

```sh
code=0
(cd "$proof/run" && set -x && "$exe") >"$proof/stdout" 2>"$proof/trace" || code=$?
printf '%s\n' "$code" >"$proof/exit"
ls -A "$proof/run" >"$proof/files"
cat "$proof/trace" "$proof/stdout" "$proof/exit"
```

## Evidence

Compare the output with each feature in the map. Require exit code zero and an empty `files` log.
The example checks HP and rank order in memory. Keep the build log, command trace, output, exit code, and file list.

## Cleanup

The example exits on its own. Remove only this run's build and empty working directory.
If the directory contains files, keep them and report the unexpected writes.

```sh
cargo clean --target-dir "$proof/target"
rmdir "$proof/run"
printf 'Evidence in %s\n' "$proof"
test -s "$proof/stdout" && test -s "$proof/trace" && test "$(cat "$proof/exit")" = 0 && test ! -s "$proof/files"
```
