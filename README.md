<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/art/hero-dark.svg">
  <img src="assets/art/hero-light.svg" width="1280" height="400"
       alt="Three copper strands gathered into a blue crimped sleeve beside the Ferrule by DummVinci wordmark and the line: a tidy Rust workspace for starting new programs.">
</picture>

[Light banner SVG](assets/art/hero-light.svg?raw=true) · [Dark banner SVG](assets/art/hero-dark.svg?raw=true) ·
[standalone mark](assets/ferrule.svg)

# Ferrule by DummVinci

A tidy Rust workspace for starting new programs.

[![CI](https://github.com/dummJo/ferrule/actions/workflows/ci.yml/badge.svg)](https://github.com/dummJo/ferrule/actions/workflows/ci.yml)
![License: proprietary, written permission required](https://img.shields.io/badge/license-proprietary-3F7FB8)
![Minimum Rust version 1.97](https://img.shields.io/badge/rust-1.97%2B-D97757)

Ferrule is a starter, not a finished program. It gives a new Rust program a Cargo workspace with a core library and a
thin command line front end, strict lints, CI on Linux, Windows and macOS, a dependency policy, and a command
that creates the repository of the next program from it. It is made by DummVinci for DummVinci's own programs and for
people DummVinci has given written permission.

The repository is public so it can be read. It is not open source: any use, copy or modification needs written
permission (see [License](#license)). Version 0.1.0, `publish = false`, nothing is published to crates.io.

## Try it

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/art/flow-dark.svg">
  <img src="assets/art/flow-light.svg" width="1280" height="490"
       alt="Workflow in five steps: check that your written permission covers the work, open an authorized checkout of dummJo/ferrule, run the example CLI, run the local checks, and let CI run on pushes to main, pull requests and weekly.">
</picture>

[Light workflow SVG](assets/art/flow-light.svg?raw=true) · [Dark workflow SVG](assets/art/flow-dark.svg?raw=true)

In text: confirm that your written permission covers the work, open an authorized checkout, run the example CLI
and the local checks. CI runs on pushes to `main`, on pull requests and weekly. Read the [license](#license) first: a
public repository is not permission to use the code.

You need a Rust toolchain (`rust-toolchain.toml` selects `stable`; the minimum is 1.97). Nothing else is needed to build.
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

Both outputs come from a fresh clone of the repository, run on 2026-12-24 with rustc 1.99.1 on Windows 11.

## What is in it

| Part | What it contains | Where |
| --- | --- | --- |
| Core library | The logic, with unit tests. Errors are typed (`thiserror`). | `crates/starter-core` |
| CLI | A thin binary named `starter`, with an integration test that runs the built binary. | `crates/starter-cli` |
| Lints | `unsafe_code` forbidden, clippy `all` and `pedantic` as warnings, `unwrap`, `expect`, `dbg!` and `todo!` warned. CI turns warnings into errors. | `Cargo.toml`, `clippy.toml` |
| CI | Format and clippy, tests on three operating systems, a minimum-Rust-version build, the license and language guards, a generated program that runs its own checks, `cargo-deny`. | `.github/workflows/ci.yml` |
| Dependency policy | Advisories, yanked crates, license allow list and registry allow list. | `deny.toml` |
| Upstream check | Compares the pinned versions of two tracked developer tools with their registries and flags a moved, archived, forked or relicensed upstream. Runs weekly. | `xtask/src/upstream.rs`, `upstream.json`, `.github/workflows/upstream-watch.yml` |
| New program generator | Clones committed Ferrule files into a new local history, renames the crates and binary, runs the checks and commits locally. | `xtask/src/generate.rs` |
| License guard | Fails if `LICENSE` or the manifests drift to another license. | `xtask/src/license.rs` |
| Program-language guard | Fails if `crates/` or `xtask/` holds another language's sources, a build script that calls a compiler, a `-sys` or other native-binding dependency, `extern "C"` or an edition other than 2024. A heuristic, not proof. Exceptions go in an allowlist that needs written approval. | `xtask/src/guard.rs`, `rust-guard-allow.toml`, [docs/LANGUAGE-POLICY.md](docs/LANGUAGE-POLICY.md) |
| Release settings | Symbol stripping requested, Rust debug info off, thin LTO, abort on panic. What they do and do not achieve is in [Protection and its limits](#protection-and-its-limits). | `Cargo.toml`, `docs/DISTRIBUTION.md` |

## How it is put together

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/art/architecture-dark.svg">
  <img src="assets/art/architecture-light.svg" width="1280" height="592"
       alt="Workspace map: the starter CLI crate depends on the core library crate; the root Cargo.toml shares version, lints and release profile; CI runs Cargo checks, tests and the license and language guards; a weekly workflow checks the pinned tools.">
</picture>

[Light workspace SVG](assets/art/architecture-light.svg?raw=true) · [Dark workspace SVG](assets/art/architecture-dark.svg?raw=true)

The picture is the overview. The text diagram below also shows the guards and the generator.

```mermaid
flowchart LR
  subgraph rust["Rust: crates/"]
    cli["starter-cli<br/>binary: starter"] --> core["starter-core<br/>library"]
  end
  manifest["Cargo.toml<br/>version, lints, release profile"] --> rust
  subgraph tooling["Rust: xtask/ (not shipped)"]
    gen["cargo xtask new"]
    watch["cargo xtask upstream"]
    pol["cargo xtask license"]
    guard["cargo xtask guard"]
    pack["cargo xtask package"]
  end
  pins["upstream.json"] --> watch
  lic["LICENSE"] --> pol
  rust --> guard
  rust --> pack
  pack --> zip["local ZIP and checksums"]
  gen --> prog["new program repository"]
  ci[".github/workflows/ci.yml"] --> rust
  ci --> tooling
  weekly[".github/workflows/upstream-watch.yml<br/>weekly"] --> watch
```

In words: `starter-cli` depends on `starter-core`, and the shared version, lints and release profile live in the root
`Cargo.toml`. The tooling is a third crate, `xtask`, with five commands: the generator, the upstream check, the license
guard (it reads `LICENSE` and the manifests), the program-language guard (it reads the crates and the manifests, and does
not change them) and the packager.
CI builds and tests all three crates and runs the guards; a second workflow runs the upstream check every week.

```text
crates/starter-core          library with the logic
crates/starter-cli           binary starter
xtask/src/generate.rs        cargo xtask new: local program repository from Ferrule
xtask/src/upstream.rs        cargo xtask upstream: are the developer tools current?
xtask/src/license.rs         cargo xtask license: fails if the license drifts
xtask/src/guard.rs           cargo xtask guard: fails if crates/ or xtask/ is not Rust
xtask/src/package.rs         cargo xtask package: scanned local release ZIP
rust-guard-allow.toml        exceptions to that guard (empty)
assets/ferrule.svg           the standalone mark
assets/art/                  README illustrations (light and dark)
docs/                        guides, listed at the end
```

## Local checks (quality gates)

Each CI job has a local command. Run them before you commit.

| CI job | What it checks | Local command |
| --- | --- | --- |
| `check` | Formatting, clippy with warnings as errors | `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` |
| `test` | Tests on Ubuntu, Windows and macOS | `cargo test --workspace --locked` |
| `msrv` | The workspace builds with the `rust-version` in `Cargo.toml` | `cargo +1.97 check --workspace --all-targets --all-features --locked` |
| `tooling` | License guard, program-language guard, and a generated program that passes its own checks | `cargo xtask license`, `cargo xtask guard` and `cargo test -p xtask --test generate --locked -- --ignored` |
| `deny` | Advisories, licenses, sources | `cargo deny check` (`cargo install cargo-deny --locked`) |

A local run on 2026-12-24, from the fresh clone above. `cargo test` passed 137 tests; the first two groups are the
program, the others belong to `xtask`:

```text
$ cargo test --workspace --locked
     Running tests\cli.rs
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
     Running unittests src\lib.rs
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
...

$ cargo xtask license
license policy: OK

$ cargo xtask upstream --no-local
[CHECK] rust-anything: pinned 6.3.0, latest 6.4.0
      - newer upstream 6.4.0 (reviewed 6.3.0)
[OK] rea: pinned 7.2.0, latest 7.2.0
```

`cargo xtask upstream` prints `OK`, `CHECK` (a real finding) or `UNKNOWN` (a lookup failed, for example a GitHub rate
limit). With `--strict` the exit code is 0, 1 or 2 respectively. `docs/KNOWN-ISSUES.md` lists what has not been
verified, including whether the workflows have run on a GitHub runner.

## Start a new program

```sh
cargo xtask new my-tool --dry-run
cargo xtask new my-tool --local-only --source-dir .
```

```mermaid
flowchart LR
  a["clone committed files<br/>from local HEAD or Ferrule"] --> b["initialize new Git history<br/>without a remote"]
  b --> c["rename crates and binary<br/>check license and Rust policy"]
  c --> d["fmt, locked clippy<br/>and locked tests"]
  d --> e["local commit<br/>nothing is pushed"]
```

Copy is the default. Without a local source, the generator clones `https://github.com/dummJo/ferrule.git`; with
`--source-dir`, it clones only that checkout's committed `HEAD`, not uncommitted changes or local build outputs.
The offline command above uses cached Cargo dependencies and does not need `gh`. The result has
`crates/my-tool-core`, `crates/my-tool-cli`, and a `my-tool` binary. An existing target folder is never overwritten.

Ferrule is public but is not a GitHub template repository. There is no **Use this template** button; public clone and
fork remain available. The button is a GitHub shortcut, not a license control. Use `--method template` only for an
explicit GitHub creation from another repository already marked as a template. Both methods require `--create-remote`
to create a GitHub repository; the generator never pushes. See [the generator guide](docs/NEW-PROGRAM.md).

## Languages and tooling

Programs made from Ferrule are Rust programs: the code in `crates/` must be Rust, edition 2024. That is enforced by
`cargo xtask guard`, which fails on other-language sources, build scripts that call compilers, `-sys` and similar
dependencies, and `extern "C"`. It is a heuristic: a pass means none of the listed patterns was
found, not that the program is proven to be pure. Exceptions need written approval and go into `rust-guard-allow.toml`,
which is empty.

The tooling in `xtask/` is Rust too, and the guard checks it by the same rules: the generator, the upstream check, the two
guards, the packager and their tests. It is a separate crate that is never shipped, and the program does not depend on it.
Until 2026-12-24 these were Python scripts.

What is not Rust: the workflow files (YAML with a few lines of shell), and `cargo xtask upstream` starts `curl` for its
lookups. The guard's limits and the numbers of the move are in [docs/LANGUAGE-POLICY.md](docs/LANGUAGE-POLICY.md). Rattle,
a different language, was looked at and is not used: [docs/TOOLS.md](docs/TOOLS.md).

## Protection and its limits

The release profile and the repository rules reduce what a build gives away by accident. They do not stop anyone from
analyzing it.

| In place | What it does | What it does not do |
| --- | --- | --- |
| `strip = "symbols"`, `debug = false` | Requests stripping and disables Rust debug info. | Readable names and separate MSVC PDBs can remain. |
| `lto = "thin"`, `codegen-units = 1`, `panic = "abort"` | Optimizes code and avoids panic unwinding. | Does not restrict access. |
| `cargo xtask package` | Remaps build paths, scans allowlisted files and writes a local ZIP with checksums. | Cannot detect every secret or prevent analysis. |
| `LICENSE` | Section 1 requires written permission subject to sections 5–8. Section 4 prohibits reverse engineering where law permits. | Legal terms are not technical barriers. |

Published source and compiled Rust binaries can still be analyzed and reverse engineered. What limits use is the
license, access control over who sees the repository and who receives binaries, and keeping secrets out of anything you
ship. Details and the measurement behind the path remapping: [docs/DISTRIBUTION.md](docs/DISTRIBUTION.md).

## License

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/art/license-dark.svg">
  <img src="assets/art/license-light.svg" width="1280" height="409"
       alt="License summary: public visibility is not permission to use the code; ask dummJo in writing; GitHub viewing and forking rights, mandatory legal rights and earlier MIT versions stay as described in LICENSE.">
</picture>

[Light license SVG](assets/art/license-light.svg?raw=true) · [Dark license SVG](assets/art/license-dark.svg?raw=true)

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
- Programs created from Ferrule keep the source license (`LICENSE` is copied and `license-file` is
  kept in `Cargo.toml`). The copyright holder line may be adjusted for a program; do not remove the written-permission
  terms or switch to another license without a decision by dummJo. `cargo xtask license` and its tests
  fail if the license drifts back to MIT.

## Documents

- [docs/NEW-PROGRAM.md](docs/NEW-PROGRAM.md): the generator, what it renames, its limits.
- [docs/DISTRIBUTION.md](docs/DISTRIBUTION.md): what to ship, release settings, what they do not protect.
- [Packaging checklist](docs/PROTECTION.md), [written permission](docs/PERMISSION.md) and [private reports](SECURITY.md).
- [docs/KNOWN-ISSUES.md](docs/KNOWN-ISSUES.md): what is not fixed or not verified, and why.
- [docs/TOOLS.md](docs/TOOLS.md): the two tracked developer tools, and Rattle (not used); read it before using them.
- [docs/LANGUAGE-POLICY.md](docs/LANGUAGE-POLICY.md): the program is Rust, what the guard checks and misses, exceptions,
  what changed when the tooling moved from Python to Rust.
- [docs/AUTHENTICITY.md](docs/AUTHENTICITY.md): how to tell where a revision came from (signed tag) from whether a
  package is intact (`SHA256SUMS`). Signed releases are not active yet.
- [docs/BRANDING.md](docs/BRANDING.md): name, tagline, About text, topics and naming rules.
- [AGENTS.md](AGENTS.md): rules for coding agents working in this workspace.

---

Ferrule is written and maintained by [dummJo / DummVinci](https://github.com/dummJo).
Copyright (c) 2026 dummJo. Terms: [LICENSE](LICENSE). Authorship and provenance: [NOTICE](NOTICE).
