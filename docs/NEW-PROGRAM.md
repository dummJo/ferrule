# New program from this template

`scripts/new-from-starter.py` turns this template into a new program repository: it creates the GitHub repo from the
template, clones it, renames the crates and the binary, runs the same checks as CI, and commits locally.
Python 3 standard library only; works on Windows, Linux and macOS. Needs `gh` (logged in), `git` and `cargo` on PATH.

## Before you run it

1. **Pick the name.** Lowercase kebab-case (`my-tool`), at most 40 characters, starting with a letter. It becomes the
   repository name, the binary name (`my-tool`), and the crates `my-tool-core` / `my-tool-cli`
   (library path `my_tool_core`). Names that are reserved or equal to the template's are refused.
2. **Public means public, not open source.** The default is a **public** repository: anyone can see it, but the
   license still requires written permission for any use. Never commit price lists, rates, client personal
   data, internal documents or credentials to it; this includes git history, which is hard to clean afterwards. If
   the program touches such data, pass `--private` and keep the data out of the repo anyway.
3. The template repo must be marked as a template (Settings > Template repository). The script checks this and stops
   if it is not. It never changes repository settings, visibility or billing. Turning the flag off (see the
   "Template button" section of `docs/DISTRIBUTION.md`) makes this script stop at preflight until its flow is changed.

## Run it

```sh
# 1. See exactly what would happen. Creates nothing; read-only gh checks only.
python scripts/new-from-starter.py my-tool --dry-run

# 2. Create for real. You must type the repo name (owner/name) to confirm.
python scripts/new-from-starter.py my-tool

# Other options
#   --owner OWNER        default dummJo
#   --template-repo OWNER/REPO   template to create from (default dummJo/ferrule, the TEMPLATE_REPO constant in the
#                                script; the earlier spelling --template still works)
#   --private            private repo instead of public
#   --parent DIR         where the checkout goes (default: next to this checkout)
#   --yes                skip the typed confirmation (for automation)
#   --skip-checks        rename only; no cargo, no commit
```

Steps of a real run: preflight (tools, `gh` login, template flag, target repo and folder must not exist) ->
`gh repo create <owner>/<name> --template dummJo/ferrule --public` -> `gh repo clone` (retried, a repo created
from a template is filled in a few seconds late) -> rename -> `cargo fmt --all`, `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace` -> local commit
`Rename starter crates to <name>`. **Nothing is pushed**: review, then `git -C <checkout> push`.

If a check fails the script stops, does not commit, and leaves the checkout for you to fix.

## What the rename touches

| From | To |
| --- | --- |
| crate `starter-core`, folder `crates/starter-core` | `<name>-core` |
| crate `starter-cli`, folder `crates/starter-cli` | `<name>-cli` |
| binary `starter` (`[[bin]]`, `CARGO_BIN_EXE_starter` in the integration test) | `<name>` |
| `starter_core` (use paths) | `<name>_core` |
| `dummJo/ferrule` (`repository`, user agent in `check_upstream.py`; also any `--template-repo` slug) | `<owner>/<name>` |
| crate descriptions, CLI help line, `Cargo.lock` package names | `<name>` |
| `README.md` | regenerated for the new program (TODO line for you to fill in) |

Removed from the new repo because they only make sense in the template: `scripts/new-from-starter.py`,
`scripts/test_new_from_starter.py`, `docs/NEW-PROGRAM.md`, and the template's own branding (`assets/ferrule.svg`,
`scripts/test_brand_assets.py`, `scripts/test_readme.py`, `docs/BRANDING.md`). A program does not inherit the Ferrule
name or logo; see `docs/BRANDING.md` for the naming rules. Kept: CI, `deny.toml`, `scripts/check_upstream.py` and its
tests, `upstream.json`, `docs/TOOLS.md`, `docs/KNOWN-ISSUES.md`, `docs/DISTRIBUTION.md` (without its template-only
section), `scripts/license_policy.py` and its tests, and `LICENSE`: the DummVinci Proprietary License (Written
Permission Required). The copyright holder line may be adjusted; do not remove the written-permission terms or switch
to MIT or another license without a decision by dummJo.

After renaming, the script fails if the word `starter` still appears anywhere except the generated README, and if the
license policy is broken: `LICENSE` missing, MIT text (`MIT License`, `Permission is hereby granted`) in it, a missing
key clause, `license = "MIT"` (or any SPDX `license =`) in a `Cargo.toml`, or `license-file` missing. The same check
runs in the new repo's tests (`scripts/test_license_policy.py`), so CI catches a later drift too.

The generator also checks the renamed tree with `scripts/rust_only_guard.py` before Cargo checks or local commit.
`--skip-checks` skips Cargo and the commit, not the license or language guard. The new program keeps the guard, its
tests, the default-empty `rust-guard-allow.toml` and the [language policy](LANGUAGE-POLICY.md).

## License of the new program

Same as this template, by default. A **public** repository is visible to everyone but is not open source: every use
still needs written permission. Before pushing anything, read `docs/DISTRIBUTION.md` for what must not be published
(debug symbols, `target/`, local paths, credentials) and why release hardening is not protection.

## Try it without GitHub

```sh
python scripts/new-from-starter.py my-tool --local-from . --parent /some/scratch/dir
```

Copies this checkout (without `.git` and `target`), renames and runs the checks. No `gh`, no git, no repo. This is how
the rename is verified; the unit tests (`python -m unittest discover -s scripts -p "test_*.py"`) cover the rest of the
flow with a fake `gh`, and `STARTER_E2E=1` adds the real cargo run to them.

## Limits

- The default template is `dummJo/ferrule` (`TEMPLATE_REPO` in the script). Until the GitHub repository carries that
  name, preflight stops with `cannot read template`; pass `--template-repo OWNER/REPO` with the current slug meanwhile.
- The GitHub half (`gh repo create` / `gh repo clone`) is covered by tests with a fake `gh`, not by a run against
  GitHub. First real use is the first real test; start with `--dry-run`.
- The clone happens only after the repo exists; if the clone fails the repo stays on GitHub and you clone and rename
  by hand (rerun is refused because the repo exists).
