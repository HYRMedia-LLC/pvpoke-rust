# Build and test

Install [Rust with rustup](https://rustup.rs/). The verification and sync scripts also require Git and `jq`.
Run these commands at the repository root.

```sh
rustup toolchain install
cargo build --locked --release
cargo run --locked --example battle
```

Cargo downloads the crates in [Cargo.lock](../Cargo.lock) on the first build.
The example includes the full [PvPoke game master](../data/gamemaster.json) at compile time.
You can run the compiled example offline.

## Measure ranking time

```sh
cargo run --locked --release --example benchmark
```

The [benchmark](../examples/benchmark.rs) loads the game master once.
It measures the time for `ranker::run` with the matchup matrix enabled.
It reports the median for the two-species example and for the full Great League cup.
Use the same computer and game master for each comparison.
A [second benchmark](../examples/benchmark_shared.rs) measures the IV combinations, the cup list, the overall ranking and the team rules.

```sh
cargo run --locked --release --example benchmark_shared
```

## Check a change

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
scripts/lint/methods.sh
scripts/lint/exceptions.sh
scripts/verify.sh
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps
```

Clippy rejects a function with more than 100 lines or a cognitive complexity above 25.
[methods.sh](../scripts/lint/methods.sh) rejects a type with more than 25 methods, not counting trait implementations.
Split a function or type over a limit by the jobs that it does. Do not raise a limit.
[exceptions.sh](../scripts/lint/exceptions.sh) rejects `allow` and `expect` attributes. Fix the finding instead.
If you change a script in `scripts/lint` or `scripts/ci`, run its test in the same folder.

CI also checks the shell scripts, workflows, crates and document links.
Install [ShellCheck](https://www.shellcheck.net/), [shfmt](https://github.com/mvdan/sh), [actionlint](https://github.com/rhysd/actionlint), [zizmor](https://docs.zizmor.sh/), [cargo-deny](https://embarkstudios.github.io/cargo-deny/) and [lychee](https://lychee.cli.rs/) to run these checks.
Use the versions in the [CI workflow](../.github/workflows/ci.yml).

```sh
scripts/lint/shell.sh
actionlint
zizmor --persona=auditor --no-config .github
cargo deny --locked check
lychee --offline --include-fragments README.md docs .agents
.agents/skills/verify/verify-sync.sh
```

[shell.sh](../scripts/lint/shell.sh) runs ShellCheck with all optional checks and rejects a script that does not have the shfmt format.
[deny.toml](../deny.toml) rejects crates with a security advisory, yanked or unmaintained crates, duplicate versions and new licenses.

[dedupe-invariants.json](../scripts/dedupe-invariants.json) holds SMT-LIB 2 models of the shared rules, for [Z3](https://github.com/Z3Prover/z3). They are models: the tests in `tests/properties` and [teamrules/tests.rs](../src/teamrules/tests.rs) check the code.

Exceptions are banned. Fix the finding. Do not add a comment or a setting that turns off a check.

Open `target/doc/pvpoke_rust/index.html` for the API reference.
See the [CI workflow](../.github/workflows/ci.yml) for the complete build.

## Update the game master

The [sync workflow](../.github/workflows/gamemaster-sync.yml) checks [PvPoke master](https://github.com/pvpoke/pvpoke/blob/master/src/data/gamemaster.json) each day at 09:17 UTC.
If the file changes, the workflow runs the checks and opens a pull request for review.
It starts Rust CI directly on the update branch. This run sets the two required checks as commit statuses, because GitHub does not count the checks of such a run for a pull request.
GitHub holds the separate pull request run for approval. You do not have to approve it.
If `scripts/verify.sh` passes, the workflow closes the open sync pull requests with older data.
It skips data that already has a pull request, including closed pull requests.
Check the verification result and the upstream JavaScript changes before you merge.

To update a local checkout, run these commands.

```sh
scripts/sync-gamemaster.sh
scripts/verify.sh
```

For a specific commit on PvPoke master, supply its full SHA as the script argument or the `upstream_sha` input in GitHub Actions.
The script rejects older commits and local edits to the game master.
It copies the upstream file without changes and records the commit and blob ID in [SOURCE.json](../data/SOURCE.json).
