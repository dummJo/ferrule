# External tools

Both tools are third party. This template only tracks them in `upstream.json`; it does not vendor their code.

## rust-anything (`erkamyaman/rust-anything`, MIT)

CLI that records the behavior of an existing program, replays the same inputs against a Rust port, and reports the
differences. Install: `cargo install rust-anything --locked`, then `rust-anything doctor`.

Fit for this template: **low for a from-scratch program**, useful only if you later port something that already
exists. Do not add it to the build; it is a development-time tool.

## REA (`morluto/rea`, MIT)

Lets a coding agent inspect apps and binaries and explain how a feature works, with evidence. Install or update:
`npx rea-agents@latest setup` (installs for your agent and backs up config first). Get it only from
`github.com/morluto/rea`, `rea.tools` or the `rea-agents` npm package; the GitHub search results for "REA" contain
many forks and look-alikes.

Legal boundary (from the project's own `DISCLAIMER.md`): lawful analysis only, on software you own or are authorized
to examine. It does not support circumventing DRM or license checks, game cheats, auth bypass, or copying
proprietary code. Using REA to learn how something works and then writing your own implementation is different from
copying protected code or assets; check the license and local law of the software you analyze before you start.

## Staying current

`python scripts/check_upstream.py` compares the pinned versions in `upstream.json` with crates.io, npm and the GitHub
API, flags a renamed/archived/forked/relicensed upstream, and checks the locally installed rust-anything. Each tool is
`OK`, `CHECK` (real finding) or `UNKNOWN` (lookup failed, for example a GitHub rate limit; the script then falls back
to the registry's repository URL and license and does not call it a finding). With `--strict` the exit code is
0 / 1 / 2. `.github/workflows/upstream-watch.yml` runs the check weekly (`--strict --no-local`), opens or updates one
issue only for `CHECK`, and fails the run without an issue for `UNKNOWN`.
