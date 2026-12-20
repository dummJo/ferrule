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
scripts/license_policy.py   fails if LICENSE / Cargo.toml drift back to MIT
docs/DISTRIBUTION.md  what to ship, release hardening and its limits
```

## Start a new program

```sh
python scripts/new-from-starter.py my-tool --dry-run   # plan + read-only checks, creates nothing
python scripts/new-from-starter.py my-tool             # asks you to type owner/name, then creates it
```

It creates the repo from this template, clones it, renames `starter-core`, `starter-cli` and the `starter` binary,
runs fmt, clippy `-D warnings` and tests, and commits locally (nothing is pushed). Details and limits:
`docs/NEW-PROGRAM.md`. New repositories are created **public** unless you pass `--private`. Public means visible, not
open source (see License below), so no prices/rates, client data or credentials in them.

By hand instead: click **Use this template**, search and replace `starter-core`, `starter-cli`, `starter` and
`starter_core`, update `repository` in `Cargo.toml`, run `cargo test --workspace`. Keep `LICENSE` as it is.

## License

**Proprietary: DummVinci Proprietary License (Written Permission Required)**, see `LICENSE`. Copyright (c) 2026
dummJo.

- This repository being public does **not** make it open source. Any use, copy, modification, distribution or
  derivative work needs prior **written** permission from dummJo that names the recipient, the scope and the period.
  Using, downloading or forking the code, or no reply, is not permission. Requests can be refused without a reason.
- Reverse engineering, decompiling or disassembling binaries built from it is not allowed, to the extent the law
  permits such a restriction; rights that the law gives you and that cannot be waived by contract still apply.
- Viewing and forking within GitHub as allowed by GitHub's Terms of Service is not taken away, and not extended.
- To ask for permission, use the contact listed on the profile https://github.com/dummJo. Do not put confidential data,
  personal data, prices or credentials in public issues or discussions.
- Earlier versions: every commit before `0843b72` (the commit that introduced this proprietary license) contains the
  MIT `LICENSE`; the last commit under MIT is `f7b2c2c`. Check it with `git merge-base --is-ancestor f7b2c2c 0843b72`
  and `git log --format=%h -- LICENSE` (only `35a027b` and `0843b72` touch the file). MIT rights already received for
  those commits, and the copies people already have, are not withdrawn, and the history is not rewritten. The
  proprietary license applies to `0843b72` and later commits.
- Third-party dependencies (Cargo crates, GitHub Actions) keep their own licenses.
- **Programs created from this template use the same license by default** (`LICENSE` is copied and `license-file` is
  kept in `Cargo.toml`). The copyright holder line in `LICENSE` may be adjusted for a program; do not remove the
  written-permission terms or switch to another license (such as MIT) without a decision by dummJo.
  `python scripts/license_policy.py` and its tests fail if the license drifts back to MIT.

What hardening the release build has, and what it does not protect: `docs/DISTRIBUTION.md`.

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
- `panic = "abort"`, `strip` and `debug = false` in the release profile make smaller binaries but remove backtraces;
  change them if you need to debug release builds.
- See `docs/TOOLS.md` before using rust-anything or REA, and `docs/KNOWN-ISSUES.md` for what is not fixed yet.
