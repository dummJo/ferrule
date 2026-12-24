# New program from Ferrule

`cargo xtask new` starts a new Git repository from committed Ferrule files, renames the crates and binary,
runs the checks, and commits locally. Git and Cargo with the installed Rust toolchain, rustfmt and Clippy are needed for a full run. Configure a Git author identity for the local commit.

## Copy a checkout (the default)

Choose a lowercase kebab-case name starting with a letter, up to 40 characters. `my-tool` becomes the directory and
binary name, `my-tool-core` and `my-tool-cli` the crate names, and `my_tool_core` the library import path.

```sh
# Print the plan without cloning, creating a folder or running Cargo.
cargo xtask new my-tool --local-only --source-dir . --dry-run

# Clone local HEAD, check and commit offline. Run from the Ferrule checkout.
cargo xtask new my-tool --local-only --source-dir .

# Alternatively, clone the public Ferrule repository and still create only a local program repo.
cargo xtask new my-tool
```

`--source-dir DIR` uses Git to clone the specified checkout's `HEAD`. Staged or unstaged edits, untracked files and
local `target/` outputs are not copied. The source is not changed. `--local-only` uses this checkout if
`--source-dir` is omitted and cannot be combined with `--create-remote`. With a local source the Cargo checks use
`--offline`; install the toolchain and cache dependencies before going offline. No `gh` is needed for a local-only run.

Without a local source, copy clones `dummJo/ferrule` over HTTPS. Use `--template-repo OWNER/REPO` (alias `--template`)
to select another GitHub source; this does not change the method. `--parent DIR` controls where the new checkout goes
(default: next to the checkout containing the generator). The target must not exist and must be outside a local source.

Copy removes only the clone's `.git` metadata to discard the source history and remote, then initializes a fresh local
repository. After the rename and license and language guards, it runs `cargo fmt --all`, `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`, and
`cargo test --workspace --exclude xtask --locked`. The kept `xtask` tests include one that archives and builds `HEAD`,
which does not exist before the commit; run `cargo test --workspace --locked` in the new repository afterwards.
A passing run creates one initial commit and no Git remote. On failure inspect the destination before retrying;
existing targets are never overwritten. The generator refuses symbolic links in the checkout rather than following
one outside it. `--skip-checks` runs the rename and the guards, but skips Cargo and the commit.

## What the rename touches

| From | To |
| --- | --- |
| crate `starter-core`, folder `crates/starter-core` | `<name>-core` |
| crate `starter-cli`, folder `crates/starter-cli` | `<name>-cli` |
| binary `starter` (`[[bin]]`, `CARGO_BIN_EXE_starter` in the integration test) | `<name>` |
| `starter_core` (use paths) | `<name>_core` |
| `dummJo/ferrule` (`repository`, user agent in `xtask/src/upstream.rs`; also any `--template-repo` slug) | `<owner>/<name>` |
| crate descriptions, CLI help line, `Cargo.lock` package names | `<name>` |
| `README.md` | regenerated for the new program (TODO line for you to fill in) |

Removed from the new repo because they belong to Ferrule: `xtask/src/generate.rs`,
`xtask/tests/generate.rs`, `docs/NEW-PROGRAM.md`, and Ferrule's branding (`assets/ferrule.svg`,
`xtask/tests/brand.rs`, `xtask/tests/readme.rs`, `xtask/tests/authorship.rs`, `docs/BRANDING.md`,
`docs/AUTHENTICITY.md`, `docs/site/index.html`) and the eight README illustrations `assets/art/*.svg`, listed by name in
`TEMPLATE_ONLY`. Text between `template-only` markers is cut from the files that stay. Files you add under `assets/` yourself are not touched; folders left empty are removed. A program does
not inherit the Ferrule name or logo; see `docs/BRANDING.md` for the naming rules. Kept: CI, `deny.toml`,
the rest of `xtask/` with its tests, `upstream.json`, `docs/TOOLS.md`, `docs/KNOWN-ISSUES.md`, `docs/DISTRIBUTION.md` (without its Ferrule-specific
section), and `LICENSE`: the DummVinci Proprietary License (Written
Permission Required). The copyright holder line may be adjusted; do not remove the written-permission terms or switch
to MIT or another license without a decision by dummJo.

After renaming, the generator fails if the word `starter` still appears anywhere except the generated README, and if the
license policy is broken: `LICENSE` missing, MIT text (`MIT License`, `Permission is hereby granted`) in it, a missing
key clause, `license = "MIT"` (or any SPDX `license =`) in a `Cargo.toml`, or `license-file` missing. The same check
runs in the new repo's tests (`xtask/tests/license.rs`), so CI catches a later drift too.

The generator also checks the renamed tree with `cargo xtask guard` before Cargo checks or local commit.
`--skip-checks` skips Cargo and the commit, not the license or language guard. The new program keeps the guard, its
tests, the default-empty `rust-guard-allow.toml` and the [language policy](LANGUAGE-POLICY.md).

## GitHub repository creation is opt-in

The generator never pushes. `--create-remote` explicitly requests creating a GitHub repository, requires authenticated
`gh`, and asks for a typed `owner/name` confirmation unless `--yes` is given. `--owner` defaults to `dummJo`.
Creation uses public visibility unless `--private` is passed. In copy mode it creates an empty GitHub repository only
after the local commit and sets it as `origin`, without pushing. `--dry-run` never creates a repository; when you
request remote creation it can run read-only GitHub preflight checks. Tests simulate these calls without contacting GitHub.

`--method template` is an explicit opt-in for another GitHub source already marked as a template. It requires
`--create-remote` and checks `isTemplate` before attempting creation. Ferrule is not a GitHub template repository and
has no **Use this template** button. An explicit template request for Ferrule fails and points back to copy mode.
Disabling the template flag only removes the shortcut: the code remains public and people can still clone or fork it.
The button is not a license control, and access through GitHub is not a license grant.

## License of the new program

The generator preserves `LICENSE` and its written-permission terms. See sections 5–8 for scope and exceptions,
including GitHub platform rights, third-party terms and earlier versions published under MIT. The current proprietary
license does not withdraw MIT rights for those earlier versions. Before distributing a program, see
[docs/DISTRIBUTION.md](DISTRIBUTION.md). Keep credentials, prices, client data and other private material out of Git.
