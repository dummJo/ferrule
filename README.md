# rust-starter

A Rust workspace template: library + CLI split, strict lints, CI on three operating systems, dependency
audit, and a tracked set of upstream developer tools. Use it as a GitHub template for new programs.

## Layout

```
crates/starter-core   library with the logic (unit tests)
crates/starter-cli    thin binary `starter` (integration test against the built binary)
scripts/check_upstream.py   is rust-anything / REA still current and still the same project?
upstream.json         versions this template was last reviewed against
scripts/new-from-starter.py new program repo from this template (see docs/NEW-PROGRAM.md)
```

## Start a new program

```sh
python scripts/new-from-starter.py my-tool --dry-run   # plan + read-only checks, creates nothing
python scripts/new-from-starter.py my-tool             # asks you to type owner/name, then creates it
```

It creates the repo from this template, clones it, renames `starter-core`, `starter-cli` and the `starter` binary,
runs fmt, clippy `-D warnings` and tests, and commits locally (nothing is pushed). Details and limits:
`docs/NEW-PROGRAM.md`. Programs are **public** by default: no prices/rates, client data or credentials in them.

By hand instead: click **Use this template**, search and replace `starter-core`, `starter-cli`, `starter` and
`starter_core`, update `repository` in `Cargo.toml`, run `cargo test --workspace`.

License is MIT (`LICENSE`). Change the copyright holder and `license` in `Cargo.toml` if your program needs another
one.

## Local checks (same as CI)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo deny check        # cargo install cargo-deny --locked
python -m unittest discover -s scripts -p "test_*.py"
python scripts/check_upstream.py
```

`check_upstream.py` prints `OK`, `CHECK` (a real finding) or `UNKNOWN` (a lookup failed, e.g. GitHub rate limit; it
reads `GITHUB_TOKEN`, `GH_TOKEN` or `gh auth token`). With `--strict` the exit code is 0 / 1 / 2 respectively.

## Notes

- `rust-version = "1.97"` matches what rust-anything 6.3.0 requires; CI checks it (`msrv` job). Raise it only when you
  need to.
- `panic = "abort"` and `strip` in the release profile make smaller binaries but remove backtraces; change them if you
  need to debug release builds.
- See `docs/TOOLS.md` before using rust-anything or REA, and `docs/KNOWN-ISSUES.md` for what is not fixed yet.
