# Language policy

## The rule

The program in `crates/` is written in Rust, edition 2024. This is a decision by the owner (dummJo, 2026-12-20): a
program built from this repository must be Rust. Other languages are not a default, a convenience or something an
agent may add on its own. Rattle, a different language, was considered and is not used: see `docs/TOOLS.md`.

## What is Rust and what is not

| Part | Language | Part of the program? |
| --- | --- | --- |
| `crates/*` | Rust | Yes. This is the program. |
| `xtask/` | Rust | No. Tooling for the guards, upstream tracking, packaging and (in the template) program creation. A separate crate that is never shipped and that no crate in `crates/` depends on. |
| `.github/workflows/*.yml` | YAML with shell steps | No. CI definition. |
| `Cargo.toml`, `deny.toml`, `rust-toolchain.toml`, `rust-guard-allow.toml` | TOML | No. Configuration. |

The program and the tooling are Rust; the workflows contain a few lines of shell, and `cargo xtask upstream` starts `curl`
for its lookups. The claim that is made, and checked, is narrower: in `crates/` and `xtask/` nothing was found that is,
builds or binds other-language code.

## The guard

`cargo xtask guard` (CI: job `tooling`) checks every crate in `crates/*` and `xtask/`. `--root DIR` points it at
another checkout; the program generator runs it on the renamed result and stops when it fails. Exit code 0 means no
problem was found, 1 means problems (each is printed with its rule and path), 64 means a bad command line.

| Rule | Fails when |
| --- | --- |
| `edition` | A crate's edition is not 2024 (set in the crate or inherited from `[workspace.package]`), or is not set at all. |
| `toolchain` | `rust-toolchain.toml` is missing in the root. |
| `layout` | `crates/` or the root `Cargo.toml` is missing, a crate directory has no manifest, a manifest has no `[package]`, or a file cannot be parsed. |
| `foreign-source` | A file with the suffix of another language is anywhere under `crates/` or `xtask/` (C, C++, Objective-C, assembly, CUDA, Python, JavaScript, TypeScript, Go, Java, Kotlin, Scala, C#, F#, Zig, Swift, Dart, Ruby, PHP, Lua, Perl, Nim, Fortran, D, Rattle (`.rt`); the exact list is `FOREIGN_SUFFIXES` in `xtask/src/guard.rs`). |
| `build-script` | A build script (`build.rs` or the manifest's `build = "..."`) uses `cc`, `cmake`, `bindgen`, `cxx-build`, `autocxx`, `pyo3-build-config`, `pkg-config`, `vcpkg` or `system-deps`, asks cargo to link native libraries (`rustc-link-lib`, `rustc-link-search`), or runs a compiler, build tool, interpreter or shell with `Command::new`. A program name that is not a string literal also fails, because the guard cannot tell what it runs. |
| `dependency` | A dependency is named `cc`, `cmake`, `bindgen`, `cxx`, `cxx-build`, `autocxx`, `pyo3`, `pyo3-build-config`, `pkg-config`, `vcpkg`, `system-deps`, `napi`, or ends in `-sys`. Searched in `dependencies`, `dev-dependencies`, `build-dependencies` and their `target.*` forms of each crate, in `[workspace.dependencies]`, and (the banned names only) in `Cargo.lock`. |
| `links` | A crate manifest has `links = ...`. |
| `extern` | A `.rs` file under `crates/` or `xtask/` has `extern "<ABI>"` with an ABI other than `"Rust"` (block or function) or a `#[link(...)]` attribute. |

### What a pass does not prove

This is a heuristic. A pass means "none of the patterns above was found", not "this program is pure Rust".

- It reads text. Comments are ignored only when they fill a whole line or sit inside `/* */`; a pattern inside a string
  literal still counts, and one built at run time is invisible.
- It reads the entry file of a build script, not the modules that script includes.
- A transitive `*-sys` crate is not flagged, on purpose: pure Rust crates such as `windows-sys` carry that suffix and
  are in `Cargo.lock` today through `clap`. A transitive `cc` or `pkg-config` is flagged.
- Not detected: a proc macro that generates foreign code, a path dependency or workspace member outside `crates/` and `xtask/`, a
  binary blob, inline `asm!`, a dependency that downloads or compiles other languages at build time, a
  `Command::new` with a harmless-looking name that runs something else.
- A crate that is Rust but wraps a C library through a dependency not on the list passes.

If this matters for a release, review `Cargo.lock` and the build scripts of dependencies yourself (`cargo tree`,
`cargo deny`), or add the missing pattern to the guard together with a test.

### Exceptions

Every exception is an `[[allow]]` entry in `rust-guard-allow.toml` in the root. The file ships with no entries.

```toml
[[allow]]
rule = "dependency"        # foreign-source | build-script | dependency | links | extern
match = "libz-sys"         # crate name, or the path printed in the failure message; * is a wildcard
reason = "why Rust alone does not do, and what was considered instead"
approved_by = "dummJo, date, where the approval is recorded"
```

- An entry needs the written approval of dummJo, recorded in the commit or pull request that adds it. The guard
  cannot verify that; the review of changes to this file is the control.
- All four fields must be filled. An entry that matches nothing fails the run, so the list cannot grow silently or
  keep a stale exception.
- `edition`, `toolchain` and `layout` cannot be allowed.
- An entry covers one rule and the keys it matches, nothing else.

## Adding something that is not Rust

Do not add it to `crates/` or `xtask/`. Ask dummJo first. If it is approved, add the allowlist entry in the same change and say in
the change why the Rust alternative does not do.

<!-- template-only:start -->
## The tooling was Python until 2026-12-24

Decision by the owner (dummJo): the tooling follows the same rule as the program. The Python scripts in `scripts/` were
replaced by the `xtask` crate, with the same checks and messages where nothing below says otherwise.

| | Python (`363c51d`) | Rust (`xtask/`) |
| --- | ---: | ---: |
| Tooling lines | 1437 | 3316 |
| Test lines | 2283 | 3452 |

Counted with `wc -l`, blank and comment lines included; the numbers drift with every change.

| Python script | Now |
| --- | --- |
| `license_policy.py` | `cargo xtask license` |
| `rust_only_guard.py` | `cargo xtask guard` |
| `check_upstream.py` | `cargo xtask upstream` |
| `package_release.py` | `cargo xtask package` |
| `new-from-starter.py` | `cargo xtask new` |
| `python -m unittest discover -s scripts` | `cargo test --workspace` |

Differences on purpose:

- The guards cover `xtask/` as well, so the tooling cannot drift away from the rule it enforces.
- A bad command line exits with 64 instead of 2, which `upstream --strict` uses for a failed lookup.
- The packager accepts the identification strings of GCC, Clang and LLD in a binary when the account is called `ubuntu`,
  and still refuses the same name anywhere else.
- The packager also notices an account name after a keyword (`by`, `login`) at the very start of a document.

Costs: the first run compiles about 60 additional crates, and the guards cannot run while `xtask/` does not build. Before,
a check took seconds without a build, but needed Python 3.11.
<!-- template-only:end -->
