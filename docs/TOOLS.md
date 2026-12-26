# External tools

All tools below are third party; this repository does not vendor their code. The first two are tracked in
`upstream.json`. Rattle is only described, not tracked (see its section for why).

## rust-anything (`erkamyaman/rust-anything`, MIT)

CLI that records the behavior of an existing program, replays the same inputs against a Rust port, and reports the
differences. Install: `cargo install rust-anything --locked`, then `rust-anything doctor`.
Use 6.4.0 or later: it fixes ways an untrusted repository could delete folders outside the project or put code into
the files it generates.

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

## Rattle (optional experiment)

`anthropics/rattle` is a Rust-like, dependently typed language with machine-checked proofs, from Anthropic. It is
**not** used by this repository and **not** installed. The program in `crates/` stays Rust (`docs/LANGUAGE-POLICY.md`).
Read this section before anyone proposes it.

Checked read-only on 2026-12-20 (`gh api repos/anthropics/rattle`, `gh repo view anthropics/rattle`, the repository
README; the source tree was not cloned and nothing was built):

| Fact | What was seen |
| --- | --- |
| License | Apache-2.0 (GitHub reports `Apache-2.0`; the README adds "except where a folder's `NOTICE` or license file says otherwise", which was not checked folder by folder). This is a different license from this repository's `LICENSE`; it applies to Rattle only, and no Rattle code is copied here. |
| Status | The README opens with "Research preview. Not maintained and not accepting contributions." The repository was not archived on that date; it was created 2026-12-17 and last pushed 2026-12-17. |
| Releases | None: no GitHub release and no tag. |
| Security | The README warns that Rattle "is not security audited" and should not be used for deployment or for verifying untrusted or malicious code, and says it has known holes. |
| Platform | "We currently only support x86-64 Linux with no glibc." Nothing else is supported. |
| Build and packages | Built from source and "driven by Bazel"; "doesn't provide any package registry". |

Boundaries here: Rattle is not used in the build, in CI or in the generator, it is not a dependency, and the guard
treats its sources like any other non-Rust source in `crates/` (it fails). A trial, if dummJo wants one, belongs in a
separate directory outside this repository, on an x86-64 Linux machine, with no confidential code, and starts with
reading its threat model.

It is not in `upstream.json` on purpose. `cargo xtask upstream` evaluates packages on crates.io or npm; a source
only project with no release has no such lookup, so a pin would end `UNKNOWN` on every run (`--strict` exit 2, the
weekly workflow failing without an issue). Teaching the check a third kind of upstream for a tool this repository does
not use, and that says it is unmaintained, would add code and a weekly signal nobody can act on.

## Staying current

`cargo xtask upstream` compares the pinned versions in `upstream.json` with crates.io, npm and the GitHub
API, flags a renamed/archived/forked/relicensed upstream, and checks the locally installed rust-anything. Each tool is
`OK`, `CHECK` (real finding) or `UNKNOWN` (lookup failed, for example a GitHub rate limit; the check then falls back
to the registry's repository URL and license and does not call it a finding). With `--strict` the exit code is
0 / 1 / 2. `.github/workflows/upstream-watch.yml` runs the check weekly (`--strict --no-local`), opens or updates one
issue only for `CHECK`, and fails the run without an issue for `UNKNOWN`.
