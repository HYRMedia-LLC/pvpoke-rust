# Build and test

Install [Rust with rustup](https://rustup.rs/). Run these commands at the repository root.

```sh
rustup toolchain install
cargo build --locked --release
cargo run --locked --example battle
```

The [toolchain file](../rust-toolchain.toml) specifies the compiler, Clippy, and rustfmt.
Cargo downloads the crates in [Cargo.lock](../Cargo.lock) on the first build.
The example reads [synthetic data](../examples/gamemaster.json) at compile time.
Cinderkin wins the battle and ranks first in the garden cup.

## Check a change

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps
```

Open `target/doc/pvpoke_rust/index.html` for the API reference.
The [GitHub Actions workflow](../.github/workflows/ci.yml) runs the checks, example, and release build on Ubuntu.
