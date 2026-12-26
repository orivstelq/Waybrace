# Contributing to Waybrace

Use a branch from the current main commit. Install Rustup, a native C
toolchain and Python 3.12. The repository pins Rust 1.100.1. If your
installed stable compiler already matches, set `RUSTUP_TOOLCHAIN=stable`
and confirm `rustc -V` before building. Keep Cargo.lock in the change.

```sh
export SQLX_OFFLINE=true
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
sh scripts/check_sqlx.sh
cargo test --locked --release
cargo build --locked --release
python3 scripts/release_lab.py scenarios
python3 scripts/release_lab.py stress
```

The suite binds loopback sockets and creates temporary private databases.
Keep tests independent of commercial providers. For transaction changes,
exercise competing writers and recovery at each affected commit boundary.
For protocol changes, include malformed and interrupted messages. When
adding a migration, preserve existing files and verify the upgrade from
the previous release. Update checked SQL metadata with
`sh scripts/check_sqlx.sh update` only for changed checked queries.

Run `cargo audit` and `cargo deny check` with the versions in CI.
Review the [contract](SPEC.md), [release checks](docs/release.md) and
[security policy](SECURITY.md). Explain the failure mode, compatibility
impact and commands exercised in the pull request. Use small synthetic
reproductions and remove all secrets and identifying information.
