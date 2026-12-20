<img src="assets/ferrule.svg" width="112" height="112" alt="Ferrule by DummVinci: three loose copper strands gathered into a blue crimped sleeve">

# Ferrule by DummVinci

A tidy Rust workspace for starting new programs.

[![CI](https://github.com/dummJo/ferrule/actions/workflows/ci.yml/badge.svg)](https://github.com/dummJo/ferrule/actions/workflows/ci.yml)
![License: proprietary, written permission required](https://img.shields.io/badge/license-proprietary-3F7FB8)
![Minimum Rust version 1.97](https://img.shields.io/badge/rust-1.97%2B-D97757)

Ferrule is a starter, not a finished program. It gives a new Rust program a Cargo workspace with a core library and a
thin command line front end, strict lints, CI on Linux, Windows and macOS, a dependency policy, and a script that
creates the repository of the next program from it. It is made by DummVinci for DummVinci's own programs and for
people DummVinci has given written permission.

The repository is public so it can be read. It is not open source: any use, copy or modification needs written
permission (see [License](#license)). Version 0.1.0, `publish = false`, nothing is published to crates.io.

## Try it

You need a Rust toolchain (`rust-toolchain.toml` selects `stable`; the minimum is 1.97) and Python 3.11+ for the scripts.
From a checkout of this repository:

```sh
cargo run -p starter-cli --locked -- Jo
```

```text
Hello, Jo!
```

A blank name is refused by the library, and the binary exits with status 1:

```sh
cargo run -q -p starter-cli --locked -- " "
```

```text
Error: name must not be empty
```

Both outputs come from a fresh clone of the repository, run on 2026-12-20 with rustc 1.99.1 on Windows 11.

## What is in it

| Part | What it contains | Where |
| --- | --- | --- |
| Core library | The logic, with unit tests. Errors are typed (`thiserror`). | `crates/starter-core` |
| CLI | A thin binary named `starter`, with an integration test that runs the built binary. | `crates/starter-cli` |
| Lints | `unsafe_code` forbidden, clippy `all` and `pedantic` as warnings, `unwrap`, `expect`, `dbg!` and `todo!` warned. CI turns warnings into errors. | `Cargo.toml`, `clippy.toml` |
| CI | Format and clippy, tests on three operating systems, a minimum-Rust-version build, the Python scripts and their tests, `cargo-deny`. | `.github/workflows/ci.yml` |
| Dependency policy | Advisories, yanked crates, license allow list and registry allow list. | `deny.toml` |
| Upstream check | Compares the pinned versions of two tracked developer tools with their registries and flags a moved, archived, forked or relicensed upstream. Runs weekly. | `scripts/check_upstream.py`, `upstream.json`, `.github/workflows/upstream-watch.yml` |
| New program generator | Creates a repository from this template, renames the crates and the binary, runs the checks, commits locally. | `scripts/new-from-starter.py` |
| License guard | Fails if `LICENSE` or the manifests drift to another license. | `scripts/license_policy.py` |
| Program-language guard | Fails if `crates/` holds another language's sources, a build script that calls a compiler, a `-sys` or other native-binding dependency, `extern "C"` or an edition other than 2024. A heuristic, not proof. Exceptions go in an allowlist that needs written approval. | `scripts/rust_only_guard.py`, `rust-guard-allow.toml`, [docs/LANGUAGE-POLICY.md](docs/LANGUAGE-POLICY.md) |
| Release settings | Symbols stripped, no debug info, thin LTO, abort on panic. What they do and do not achieve is in [Protection and its limits](#protection-and-its-limits). | `Cargo.toml`, `docs/DISTRIBUTION.md` |

## How it is put together

```mermaid
flowchart LR
  subgraph rust["Rust: crates/"]
    cli["starter-cli<br/>binary: starter"] --> core["starter-core<br/>library"]
  end
  manifest["Cargo.toml<br/>version, lints, release profile"] --> rust
  subgraph py["Python 3: scripts/"]
    gen["new-from-starter.py"]
    watch["check_upstream.py"]
    pol["license_policy.py"]
    guard["rust_only_guard.py"]
  end
  pins["upstream.json"] --> watch
  lic["LICENSE"] --> pol
  rust --> guard
  gen --> prog["new program repository"]
  ci[".github/workflows/ci.yml"] --> rust
  ci --> py
  weekly[".github/workflows/upstream-watch.yml<br/>weekly"] --> watch
```

In words: `starter-cli` depends on `starter-core`, and the shared version, lints and release profile live in the root
`Cargo.toml`. Four Python scripts sit beside the crates: the generator, the upstream check, the license guard (it
reads `LICENSE` and the manifests) and the program-language guard (it reads the crates and the manifests, and does not
change them).
CI builds and tests the crates and runs the scripts; a second workflow runs the upstream check every week.

```text
crates/starter-core          library with the logic
crates/starter-cli           binary starter
scripts/new-from-starter.py  new program repository from this template
scripts/check_upstream.py    are the tracked developer tools still current?
scripts/license_policy.py    fails if the license drifts
scripts/rust_only_guard.py   fails if crates/ is not Rust
rust-guard-allow.toml        exceptions to that guard (empty)
assets/ferrule.svg           the mark above
docs/                        guides, listed at the end
```

## Local checks (quality gates)

Each CI job has a local command. Run them before you commit.

| CI job | What it checks | Local command |
| --- | --- | --- |
| `check` | Formatting, clippy with warnings as errors | `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` |
| `test` | Tests on Ubuntu, Windows and macOS | `cargo test --workspace --locked` |
| `msrv` | The workspace builds with the `rust-version` in `Cargo.toml` | `cargo +1.97 check --workspace --all-targets --all-features --locked` |
| `scripts` | License guard, program-language guard and the Python tests | `python scripts/license_policy.py`, `python scripts/rust_only_guard.py` and `python -m unittest discover -s scripts -p "test_*.py"` |
| `deny` | Advisories, licenses, sources | `cargo deny check` (`cargo install cargo-deny --locked`) |

A local run on 2026-12-20, from the fresh clone above:

```text
$ cargo test --workspace --locked
     Running tests\cli.rs
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
     Running unittests src\lib.rs
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

$ python scripts/license_policy.py
license policy: OK

$ python scripts/check_upstream.py --no-local
[OK] rust-anything: pinned 6.3.0, latest 6.3.0
[OK] rea: pinned 7.2.0, latest 7.2.0
```

`check_upstream.py` prints `OK`, `CHECK` (a real finding) or `UNKNOWN` (a lookup failed, for example a GitHub rate
limit). With `--strict` the exit code is 0, 1 or 2 respectively. `docs/KNOWN-ISSUES.md` lists what has not been
verified, including whether the workflows have run on a GitHub runner.

## Start a new program

```sh
python scripts/new-from-starter.py my-tool --dry-run   # plan and read-only checks, creates nothing
python scripts/new-from-starter.py my-tool             # asks you to type owner/name, then creates it
```

```mermaid
flowchart LR
  a["preflight<br/>gh login, template flag,<br/>target must not exist"] --> b["gh repo create<br/>from the template"]
  b --> c["gh repo clone"]
  c --> d["rename crates,<br/>binary and slug"]
  d --> e["fmt, clippy -D warnings,<br/>tests"]
  e --> f["local commit<br/>nothing is pushed"]
```

The template slug is one constant, `TEMPLATE_REPO` in `scripts/new-from-starter.py`; `--template-repo OWNER/REPO`
overrides it. The script refuses to touch a folder or repository that already exists. New repositories are created
public unless you pass `--private`. Public means visible, not open source, so keep prices, client data and credentials
out of them.

You can try the rename without GitHub. This copies the checkout, renames it, runs the license and language guards,
and skips the Cargo checks:

```sh
python scripts/new-from-starter.py my-tool --local-from . --parent <parent> --skip-checks
```

```text
OK: <parent>\my-tool renamed to my-tool
```

The result has `crates/my-tool-core` and `crates/my-tool-cli`, and the binary is `my-tool`. Run without `--skip-checks`
it also runs fmt, clippy and the tests on the copy. Details and limits: [docs/NEW-PROGRAM.md](docs/NEW-PROGRAM.md).

## Languages and tooling

Programs made from Ferrule are Rust programs: the code in `crates/` must be Rust, edition 2024. That is enforced by
`scripts/rust_only_guard.py`, which fails on other-language sources, build scripts that call compilers, `-sys` and
similar dependencies, and `extern "C"` under `crates/`. It is a heuristic: a pass means none of the listed patterns was
found, not that the program is proven to be pure. Exceptions need written approval and go into `rust-guard-allow.toml`,
which is empty.

The scripts in `scripts/` are Python 3, standard library only: the generator, the upstream check, the two guards and
their tests. They are tooling, not part of the program, and nothing from them is shipped. CI runs them, so Python 3.11
or newer is needed to use the generator and to run the full local checks, not to build a program.

This repository is therefore not written in a single language, and nothing here claims that it is. How many lines the
Python tooling has (measured), a possible move to a Rust `xtask` crate (not done, with estimates and risks) and the
guard's limits are in [docs/LANGUAGE-POLICY.md](docs/LANGUAGE-POLICY.md). Rattle, a different language, was looked at
and is not used: [docs/TOOLS.md](docs/TOOLS.md).

## Protection and its limits

The release profile and the repository rules reduce what a build gives away by accident. They do not stop anyone from
analyzing it.

| In place | What it does | What it does not do |
| --- | --- | --- |
| `strip = "symbols"`, `debug = false` | Removes the symbol table and debug info from release builds. | Does not hide the program's logic; a stripped Rust binary can still be disassembled. |
| `lto = "thin"`, `codegen-units = 1`, `panic = "abort"` | Smaller code, no unwinding. | These are size settings, not protection. They also remove backtraces. |
| Path remapping, documented | Keeps your home directory out of a release binary when you build with `--remap-path-prefix`. | It is a build flag you must set; the default build can contain local paths. |
| Do-not-publish list | Names what must not leave the machine: `target/`, symbol files, credentials, local paths, prices, client data. | It is a checklist, not a script. There is no automated release package or allow list in this repository yet. |
| `LICENSE` | Use, copying and reverse engineering need written permission, as far as the law allows such a restriction. | A license is a legal term, not a technical barrier. |

Published source and compiled Rust binaries can still be analyzed and reverse engineered. What limits use is the
license, access control over who sees the repository and who receives binaries, and keeping secrets out of anything you
ship. Details and the measurement behind the path remapping: [docs/DISTRIBUTION.md](docs/DISTRIBUTION.md).

## License

DummVinci Proprietary License (Written Permission Required), see `LICENSE`. Copyright (c) 2026 dummJo.

- This repository being public does not make it open source. Any use, copy, modification, distribution or derivative
  work needs prior written permission from dummJo that names the recipient, the scope and the period. Using,
  downloading or forking the code, or no reply, is not permission. Requests can be refused without a reason.
- To ask for permission, use the contact listed on the profile https://github.com/dummJo. Do not put confidential
  data, personal data, prices or credentials in public issues or discussions.
- Reverse engineering, decompiling or disassembling binaries built from it is not allowed, to the extent the law
  permits such a restriction; rights that the law gives you and that cannot be waived by contract still apply.
- Viewing and forking within GitHub as allowed by GitHub's Terms of Service is not taken away, and not extended.
- Earlier versions: every commit before `0843b72` (the commit that introduced this proprietary license) contains the
  MIT `LICENSE`; the last commit under MIT is `f7b2c2c`. Check it with `git merge-base --is-ancestor f7b2c2c 0843b72`
  and `git log --format=%h -- LICENSE` (only `35a027b` and `0843b72` touch the file). MIT rights already received for
  those commits, and the copies people already have, are not withdrawn, and the history is not rewritten. The
  proprietary license applies to `0843b72` and later commits.
- Third-party dependencies (Cargo crates, GitHub Actions) keep their own licenses.
- Programs created from this template use the same license by default (`LICENSE` is copied and `license-file` is
  kept in `Cargo.toml`). The copyright holder line may be adjusted for a program; do not remove the written-permission
  terms or switch to another license without a decision by dummJo. `python scripts/license_policy.py` and its tests
  fail if the license drifts back to MIT.

## Documents

- [docs/NEW-PROGRAM.md](docs/NEW-PROGRAM.md): the generator, what it renames, its limits.
- [docs/DISTRIBUTION.md](docs/DISTRIBUTION.md): what to ship, release settings, what they do not protect.
- [docs/KNOWN-ISSUES.md](docs/KNOWN-ISSUES.md): what is not fixed or not verified, and why.
- [docs/TOOLS.md](docs/TOOLS.md): the two tracked developer tools, and Rattle (not used); read it before using them.
- [docs/LANGUAGE-POLICY.md](docs/LANGUAGE-POLICY.md): the program is Rust, what the guard checks and misses, exceptions,
  the measured size of the Python tooling, the `xtask` option.
- [docs/BRANDING.md](docs/BRANDING.md): name, tagline, About text, topics and naming rules.
- [AGENTS.md](AGENTS.md): rules for coding agents working in this workspace.
