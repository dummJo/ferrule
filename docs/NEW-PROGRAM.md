# New program from this template

`scripts/new-from-starter.py` turns this template into a new program repository: it creates the GitHub repo from the
template, clones it, renames the crates and the binary, runs the same checks as CI, and commits locally.
Python 3 standard library only; works on Windows, Linux and macOS. Needs `gh` (logged in), `git` and `cargo` on PATH.

## Before you run it

1. **Pick the name.** Lowercase kebab-case (`my-tool`), at most 40 characters, starting with a letter. It becomes the
   repository name, the binary name (`my-tool`), and the crates `my-tool-core` / `my-tool-cli`
   (library path `my_tool_core`). Names that are reserved or equal to the template's are refused.
2. **Public means public.** The default is a **public** repository. Never commit price lists, rates, client personal
   data, internal documents or credentials to it; this includes git history, which is hard to clean afterwards. If
   the program touches such data, pass `--private` and keep the data out of the repo anyway.
3. The template repo must be marked as a template (Settings > Template repository). The script checks this and stops
   if it is not. It never changes repository settings, visibility or billing.

## Run it

```sh
# 1. See exactly what would happen. Creates nothing; read-only gh checks only.
python scripts/new-from-starter.py my-tool --dry-run

# 2. Create for real. You must type the repo name (owner/name) to confirm.
python scripts/new-from-starter.py my-tool

# Other options
#   --owner OWNER        default dummJo
#   --template OWNER/REPO  default <owner>/rust-starter
#   --private            private repo instead of public
#   --parent DIR         where the checkout goes (default: next to this checkout)
#   --yes                skip the typed confirmation (for automation)
#   --skip-checks        rename only; no cargo, no commit
```

Steps of a real run: preflight (tools, `gh` login, template flag, target repo and folder must not exist) ->
`gh repo create <owner>/<name> --template <owner>/rust-starter --public` -> `gh repo clone` (retried, a repo created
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
| `<owner>/rust-starter` (`repository`, user agent in `check_upstream.py`) | `<owner>/<name>` |
| crate descriptions, CLI help line, `Cargo.lock` package names | `<name>` |
| `README.md` | regenerated for the new program (TODO line for you to fill in) |

Removed from the new repo because they only make sense in the template: `scripts/new-from-starter.py`,
`scripts/test_new_from_starter.py`, `docs/NEW-PROGRAM.md`. Kept: CI, `deny.toml`, `scripts/check_upstream.py` and its
tests, `upstream.json`, `docs/TOOLS.md`, `docs/KNOWN-ISSUES.md`, `LICENSE` (change the holder if needed).

After renaming, the script fails if the word `starter` still appears anywhere except the generated README.

## Try it without GitHub

```sh
python scripts/new-from-starter.py my-tool --local-from . --parent /some/scratch/dir
```

Copies this checkout (without `.git` and `target`), renames and runs the checks. No `gh`, no git, no repo. This is how
the rename is verified; the unit tests (`python -m unittest discover -s scripts -p "test_*.py"`) cover the rest of the
flow with a fake `gh`, and `STARTER_E2E=1` adds the real cargo run to them.

## Limits

- The GitHub half (`gh repo create` / `gh repo clone`) is covered by tests with a fake `gh`, not by a run against
  GitHub. First real use is the first real test; start with `--dry-run`.
- The clone happens only after the repo exists; if the clone fails the repo stays on GitHub and you clone and rename
  by hand (rerun is refused because the repo exists).
