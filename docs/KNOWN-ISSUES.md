# Known issues and decisions

Things found in review that are not fixed, or fixed only in part, with the reason. Each says what is proven and what
is only suspected.

## CI has never run on GitHub Actions

Fact: the repository's Actions could not run (billing). Everything in `.github/workflows/` was checked by reading it,
by running the same commands locally, and for the upstream watch by executing its shell steps against a fake `gh`.
Not verified on a runner: that `python3` is on `ubuntu-latest` (expected, not tested here), the
`dtolnay/rust-toolchain@master` + `toolchain:` input form of the `msrv` job, and the action versions themselves.
Treat the first real run as the real test.

## Third-party actions are pinned by tag, not by commit SHA

Fact: `actions/checkout`, `Swatinem/rust-cache`, `EmbarkStudios/cargo-deny-action` are pinned to version tags;
`dtolnay/rust-toolchain` follows a branch (`stable`, `master`) by design. A moved tag or compromised branch would run
in CI with `contents: read` (upstream watch: `issues: write`). Not changed: pinning SHAs without being able to run the
workflows risks breaking CI for a hardening gain that is moderate. To do later: resolve each tag to a commit SHA with
`gh api`, pin, keep the tag in a comment, and let Dependabot update them.

## Floating `stable` toolchain with `-D warnings`

Opinion/probability: a new stable Rust release can add lints that turn a green CI red without any code change, and
`pedantic` clippy makes that more likely. This is intended (early signal), and the weekly CI schedule surfaces it
within a week instead of at the next push. If it becomes noise, pin the toolchain in `rust-toolchain.toml` and bump
it deliberately.

## `rea` install command is not version-pinned

`docs/TOOLS.md` and `upstream.json` use `npx rea-agents@latest setup`. `check_upstream.py` verifies that the npm
package's repository URL and license still match the pinned project, but running `@latest` still installs whatever is
published at that moment, including a version you have not reviewed. To do later: install `rea-agents@<pinned>`.

## Registry-only fallback never reports OK

By design. When the GitHub API is unavailable, `check_upstream.py` can verify the version, the registry's repository
URL and license, but not archived/fork/rename. The tool then stays `UNKNOWN`, and `--bump` refuses (use `--force`
only after checking by hand).

## Version comparison ignores pre-releases

`1.0.0-rc.1` compares equal to `1.0.0`. Harmless today (crates.io `max_stable_version` and npm `latest` are stable
releases) but wrong if a pin is ever set to a pre-release.
