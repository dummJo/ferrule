# Language policy

## The rule

The program in `crates/` is written in Rust, edition 2024. This is a decision by the owner (dummJo, 2026-12-20): a
program built from this repository must be Rust. Other languages are not a default, a convenience or something an
agent may add on its own. Rattle, a different language, was considered and is not used: see `docs/TOOLS.md`.

## What is Rust and what is not

| Part | Language | Part of the program? |
| --- | --- | --- |
| `crates/*` | Rust | Yes. This is the program. |
| `scripts/*.py` | Python 3, standard library only | No. Tooling for checks, upstream tracking and (in the template) program creation. Nothing from it is compiled into or shipped with the program. |
| `.github/workflows/*.yml` | YAML with shell steps | No. CI definition. |
| `Cargo.toml`, `deny.toml`, `rust-toolchain.toml`, `rust-guard-allow.toml` | TOML | No. Configuration. |

So the repository as a whole is **not** written only in Rust, and no document here says it is. The claim that is made, and
checked, is narrower: the program in `crates/` is Rust and nothing that would build or bind other-language code was found
there.

## The guard

`python scripts/rust_only_guard.py` (CI: job `scripts`) checks every crate in `crates/*`. `--root DIR` points it at
another checkout; the program generator runs it on the renamed result and stops when it fails. Exit code 0 means no
problem was found, 1 means problems (each is printed with its rule and path), 2 means a bad command line.

| Rule | Fails when |
| --- | --- |
| `edition` | A crate's edition is not 2024 (set in the crate or inherited from `[workspace.package]`), or is not set at all. |
| `toolchain` | `rust-toolchain.toml` is missing in the root. |
| `layout` | `crates/` or the root `Cargo.toml` is missing, a crate directory has no manifest, a manifest has no `[package]`, or a file cannot be parsed. |
| `foreign-source` | A file with the suffix of another language is anywhere under `crates/` (C, C++, Objective-C, assembly, CUDA, Python, JavaScript, TypeScript, Go, Java, Kotlin, Scala, C#, F#, Zig, Swift, Dart, Ruby, PHP, Lua, Perl, Nim, Fortran, D, Rattle (`.rt`); the exact list is `FOREIGN_SUFFIXES` in the script). |
| `build-script` | A build script (`build.rs` or the manifest's `build = "..."`) uses `cc`, `cmake`, `bindgen`, `cxx-build`, `autocxx`, `pyo3-build-config`, `pkg-config`, `vcpkg` or `system-deps`, asks cargo to link native libraries (`rustc-link-lib`, `rustc-link-search`), or runs a compiler, build tool, interpreter or shell with `Command::new`. A program name that is not a string literal also fails, because the script cannot tell what it runs. |
| `dependency` | A dependency is named `cc`, `cmake`, `bindgen`, `cxx`, `cxx-build`, `autocxx`, `pyo3`, `pyo3-build-config`, `pkg-config`, `vcpkg`, `system-deps`, `napi`, or ends in `-sys`. Searched in `dependencies`, `dev-dependencies`, `build-dependencies` and their `target.*` forms of each crate, in `[workspace.dependencies]`, and (the banned names only) in `Cargo.lock`. |
| `links` | A crate manifest has `links = ...`. |
| `extern` | A `.rs` file under `crates/` has `extern "<ABI>"` with an ABI other than `"Rust"` (block or function) or a `#[link(...)]` attribute. |

### What a pass does not prove

This is a heuristic. A pass means "none of the patterns above was found", not "this program is pure Rust".

- It reads text. Comments are ignored only when they fill a whole line or sit inside `/* */`; a pattern inside a string
  literal still counts, and one built at run time is invisible.
- It reads the entry file of a build script, not the modules that script includes.
- A transitive `*-sys` crate is not flagged, on purpose: pure Rust crates such as `windows-sys` carry that suffix and
  are in `Cargo.lock` today through `clap`. A transitive `cc` or `pkg-config` is flagged.
- Not detected: a proc macro that generates foreign code, a path dependency or workspace member outside `crates/`, a
  binary blob, inline `asm!`, a dependency that downloads or compiles other languages at build time, a
  `Command::new` with a harmless-looking name that runs something else.
- A crate that is Rust but wraps a C library through a dependency not on the list passes.

If this matters for a release, review `Cargo.lock` and the build scripts of dependencies yourself (`cargo tree`,
`cargo deny`), or add the missing pattern to the script together with a test.

### Exceptions

Every exception is an `[[allow]]` entry in `rust-guard-allow.toml` in the root. The file ships with no entries.

```toml
[[allow]]
rule = "dependency"        # foreign-source | build-script | dependency | links | extern
match = "libz-sys"         # crate name, or the path printed in the failure message; * is a wildcard
reason = "why Rust alone does not do, and what was considered instead"
approved_by = "dummJo, date, where the approval is recorded"
```

- An entry needs the written approval of dummJo, recorded in the commit or pull request that adds it. The script
  cannot verify that; the review of changes to this file is the control.
- All four fields must be filled. An entry that matches nothing fails the run, so the list cannot grow silently or
  keep a stale exception.
- `edition`, `toolchain` and `layout` cannot be allowed.
- An entry covers one rule and the keys it matches, nothing else.

## Adding something that is not Rust

Do not add it to `crates/`. Ask dummJo first. If it is approved, add the allowlist entry in the same change and say in
the change why the Rust alternative does not do.

<!-- template-only:start -->
## The Python tooling in this repository (measured)

Measured on 2026-12-20 with `wc -l scripts/*.py` in the commit that adds this section (line counts include blank and
comment lines; they are not statements and they will drift as the scripts change; re-run the command).

| Group | Files | Lines |
| --- | --- | --- |
| Tooling | `check_upstream.py`, `license_policy.py`, `new-from-starter.py`, `rust_only_guard.py` | 1182 |
| Tests | `test_brand_assets.py`, `test_check_upstream.py`, `test_license_policy.py`, `test_new_from_starter.py`, `test_readme.py`, `test_rust_only_guard.py` | 1545 |
| Total | 10 files | 2727 |

For comparison, the commit before the guard (`4ea55c1`) had 1869 lines in 8 files (824 tooling, 1045 tests).

Programs made by the generator keep `check_upstream.py`, `license_policy.py`, `rust_only_guard.py` and their tests, and
lose `new-from-starter.py`, `test_new_from_starter.py`, `test_brand_assets.py` and `test_readme.py`.

## Option, not done: an `xtask` crate instead of the Python scripts

An `xtask` is a small internal Rust crate (run as `cargo run -p xtask -- <command>`) that holds the repository's own
tooling. Replacing `scripts/*.py` with one would make every executable line in the repository Rust. It has **not**
been started and nothing in this repository depends on it. The figures below are estimates (estimasi); no prototype
was written and none of them was measured.

| Aspect | Estimate (estimasi) |
| --- | --- |
| Lines moved | All of the tooling and its tests: about 1182 tooling lines and 1545 test lines of Python today. A Rust version of string, regex, JSON and TOML handling is usually longer than Python; 1.3 to 2 times as many lines is a reasonable guess, so roughly 1500 to 2400 tooling lines and 2000 to 3100 test lines. |
| New dependencies | A JSON and TOML parser (`serde`, `serde_json`, `toml`), `regex`, an HTTP client for `check_upstream.py` (or shelling out to `gh api` or `curl`), `tempfile` for tests. A TLS-capable HTTP client can pull in crates that compile C or assembly at build time (my understanding, not verified here); if `xtask` sat inside `crates/` it would then trip this repository's own guard. It should live outside `crates/` or shell out. |
| CI | The `scripts` job would build `xtask` before it runs anything: minutes instead of seconds on a cold cache, less with `rust-cache`. Python would no longer be needed in CI, in `upstream-watch.yml` or on a developer machine. The weekly upstream watch would also need a Rust build. |
| Generator | `new-from-starter.py` becomes Rust, so creating the very first program needs a compiled generator. It must delete its own source from the new program (the crate, its `Cargo.toml` member entry, `Cargo.lock`), which the Python version only does for loose files. |
| Tests | About 1500 lines of tests encode edge cases (fake `gh`, rate limits, rename leftovers, license drift). They can be ported but a port may silently lose cases; Python's mocking has no short equivalent in Rust, so the code would need injection points. |
| Risks | Regressions in behavior that is tested today; Windows path and quoting differences; a guard that needs a compile before it can say "this is Rust" (slower feedback, and the guard cannot run if the workspace does not build); a rewrite whose benefit is mostly consistency of the claim. |

Opinion, not a measurement: the rule that matters is that the program is Rust, and the guard enforces that for
`crates/` today. Python tooling that is small, tested and not shipped does not touch that rule. A rewrite is worth
considering if Python becomes a real obstacle (not available where the tooling must run, or a bug class the tests do not
catch) or if dummJo wants the whole repository's code in one language as a matter of policy. The strongest argument for
doing it anyway: a policy that says "Rust" while its own gate scripts are Python is easy to read as "the rule has
exceptions", and the guard is the one place where that reading would be costly. The decision is dummJo's.
<!-- template-only:end -->
