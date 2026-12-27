---
name: verify
description: Verify pvpoke-rust, the Rust library that ports PvPoke's battle simulator and rankings, through its public API from programs outside the crate. Compares rankings, rosters and IVs with PvPoke's JavaScript and, byte by byte, with an older commit, and checks the game master sync. Use it after a change to data, stats, IVs, movesets, battles, rosters, team rules, rankings or ranking files, and before you claim that a refactor changes no result.
---

# Verify pvpoke-rust

The product is a library. Its user is a Rust program that calls the public API, so each check runs such a program.

## Launch

Run commands at the repository root with Git, Bash, jq and the [Rust toolchain](../../../rust-toolchain.toml).
`drive-api.sh` also needs [Node.js](https://nodejs.org/) and `shasum`. It uses the Node.js on `PATH`.

There is no server. Each script builds its programs in a new directory, runs them and stops. With `CARGO_TARGET_DIR` set,
`scripts/verify.sh` builds in that directory and keeps it. CI does this to reuse the compiled dependencies. Cargo can download
dependencies on the first build.

- `scripts/verify.sh` runs the tests, then builds the [battle example](../../../examples/battle.rs) and runs it in an
  empty directory. The `Loaded` line confirms that the data is usable.
- `drive-api.sh` builds a separate crate that depends on this checkout by path. It gets the ranking files and the
  JavaScript from PvPoke at the commit in [SOURCE.json](../../../data/SOURCE.json). `== IV spreads` in its output
  confirms that the programs run.

## Doctor

```sh
scripts/verify.sh --doctor
```

Run it first and after a failure. This read-only check must print the path to this checkout's battle example, the Git
blob ID and the data counts. If it fails, check the source record and the Cargo manifest.

## Drive

Use the [feature map](features/README.md) to select the feature and its expected output.

```sh
scripts/verify.sh
.agents/skills/verify/drive-api.sh
.agents/skills/verify/drive-api.sh --base origin/main
.agents/skills/verify/drive-api.sh --base origin/main fantasy/1500 willpower/1500
.agents/skills/verify/verify-sync.sh
```

- `scripts/verify.sh` proves the load, the battle and the ranking of one pair.
- `drive-api.sh` proves all other API features. Without arguments, the JavaScript ranks `fantasy/1500` and `little/500`.
  Give `<cup>/<cp>` arguments for other formats.
- `--base <commit>` builds the same program against an older commit and compares every result. Use it for a change that
  must not change a result.
- `verify-sync.sh` proves the sync of the game master. Run it for a change to the sync script or its workflow.

`drive-api.sh` and `verify-sync.sh` require access to GitHub. They only read public data.
Each run uses its own directory, so two runs can overlap. Keep the source files unchanged during a run.
The full drive takes some minutes: the library ranks all formats fast, but the JavaScript is slow.

## Evidence

Each script prints its evidence directory (`Evidence: ...`) under the Git directory.
`git rev-parse --absolute-git-dir` gives the parent directory.

- API tests and example (`verify.*`): `SOURCE.json`, `tests`, `build.log`, `trace`, `stdout`, `exit` and `files`.
  Require exit 0, the expected output and an empty file list. Inspect unexpected writes in `run/`.
- API drive (`verify-api.*`): `commit`, `changes`, `trace`, `shared.txt`, `engine.txt`, `js.txt`, `js-files`,
  `checksums`, `exit` and the result files in `head/`. Require exit 0.
  `js-files` lists the files that are equal to those of the JavaScript.
- Sync (`verify-sync.*`): `before.json`, `after.json`, `master.json`, `rollback`, `trace` and `exit`.

Standards of proof:

- Use real upstream data and the public API. A unit test of a private item is not proof.
- Keep the command, its output, the written files and the exit code. Record the evidence path with the feature ID.
- An equal result needs the `cmp` or `diff` in `trace`, not a look at the ratings.
- Report each failed or skipped feature ID and its cause.

## Cleanup

The scripts remove their scratch files on exit, also after a failure. No server stays active.
Check that the evidence remains and that the temporary `target/` and `work/` directories are gone.
Keep any unexpected files for diagnosis. The evidence of an API drive is about 200 MB: delete its `head/rankings/` when
you do not need the files, and keep `checksums`.

## Helpers

- [scripts/verify.sh](../../../scripts/verify.sh) `[--doctor]` runs the tests and the example.
- [drive-api.sh](drive-api.sh) `[--base <commit>] [<cup>/<cp>...]` runs the API programs and the comparisons.
  - [consumer/engine.rs](consumer/engine.rs) writes rosters, IVs, battles and rankings. It calls only functions that
    older commits also have. Keep it that way, or `--base` cannot build it.
  - [consumer/shared.rs](consumer/shared.rs) calls the newer functions, prints the values and stops at a wrong one.
  - [consumer/common.rs](consumer/common.rs) holds the parts that both programs use.
  - [pvpoke-reference.mjs](pvpoke-reference.mjs) runs PvPoke's scripts and writes the same files. `drive-api.sh` calls it.
- [verify-sync.sh](verify-sync.sh) runs the sync command in a disposable copy. It does not push a branch or open a pull request.
