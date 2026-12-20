# rust-starter

A Rust workspace template: library + CLI split, strict lints, CI on three operating systems, dependency
audit, and a tracked set of upstream developer tools. Use it as a GitHub template for new programs.

## Layout

```
crates/starter-core   library with the logic (unit tests)
crates/starter-cli    thin binary `starter` (integration test against the built binary)
scripts/check_upstream.py   is rust-anything / REA still current and still the same project?
upstream.json         versions this template was last reviewed against
```

## Start a new program

1. Click **Use this template** (create the new repo **public** if that is the plan).
2. Rename crates: search for `starter-core`, `starter-cli`, `starter` and replace; update `repository` in `Cargo.toml`.
3. License is MIT (`LICENSE`). Change the copyright holder and `license` in `Cargo.toml` if your program needs another one.
4. `cargo test --workspace`

## Local checks (same as CI)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo deny check        # cargo install cargo-deny --locked
python scripts/check_upstream.py
```

## Notes

- `rust-version = "1.97"` matches what rust-anything 6.3.0 requires; raise it only when you need to.
- `panic = "abort"` and `strip` in the release profile make smaller binaries but remove backtraces; change them if you
  need to debug release builds.
- See `docs/TOOLS.md` before using rust-anything or REA.
