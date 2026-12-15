# Build and test

Install [Rust with rustup](https://rustup.rs/). Run these commands at the repository root.

```sh
rustup toolchain install
cargo build --locked --release
cargo run --locked --example battle
```

Cargo downloads the crates in [Cargo.lock](../Cargo.lock) on the first build.
The example reads [synthetic data](../examples/gamemaster.json) at compile time.

## Check a change

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
scripts/verify.sh
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps
```

Open `target/doc/pvpoke_rust/index.html` for the API reference.
See the [CI workflow](../.github/workflows/ci.yml) for the complete build.
