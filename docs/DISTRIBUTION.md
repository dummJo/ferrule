# Distribution and reverse engineering

This repository is under the MIT License, see `LICENSE`. This page covers what to ship, what not to ship, and what the defensive build settings do and do not achieve.

## What protects the code, and what does not

Be clear about the limits first:

- **Published source code and Rust binaries can still be analyzed and reverse engineered.** Anyone who can read a
  public repository, or who receives a binary, can study it with ordinary tools. Nothing in this repository makes that
  impossible, and no build setting does.
- The hardening below only **raises the cost** of analysis and avoids leaking things by accident (local paths, debug
  symbols, credentials). It is not protection.
- The MIT License lets anyone use, copy, change and sell the code. It asks them to keep the copyright line and the
  license text. It does not keep anything private.
- Real protection of private material comes from two things together:
  1. **Access control**: who can see the repository and who receives binaries. A public repository is visible to
     everyone; that is a choice, not a default to forget about.
  2. **Not shipping secrets to the client**: anything that must stay secret (keys, pricing logic, proprietary
     algorithms) stays on a server or in a private component the user never receives.

Do not add anti-debugging, anti-analysis, obfuscation, packers or similar code to this workspace. They break tooling,
trigger antivirus false positives, make bugs harder to fix, and do not change the conclusion above.

## Release build settings

Already set in `[profile.release]` of `Cargo.toml`:

| Setting | Effect |
| --- | --- |
| `strip = "symbols"` | asks the linker to strip symbols where supported; readable names may remain |
| `debug = false` | disables Rust debug info, but MSVC can still emit a separate PDB |
| `lto = "thin"`, `codegen-units = 1` | controls optimization, not access |
| `panic = "abort"` | aborts instead of unwinding; panic messages may still contain paths |

Run `cargo xtask package` for a local, locked build with workspace, Cargo home, sysroot
and target directory remapping. It scans the allowlisted files before writing a ZIP and checksums to `dist-out/`.
It counts byte occurrences of machine paths, not matching lines as `grep -c` would. Check the exit status:
old packages can remain after a failed run. See [distribution controls and limits](PROTECTION.md) for the
measurement method, source archive exclusions and release checklist. Report concerns [privately](../SECURITY.md).

## Do not publish

- `target/` (it is in `.gitignore`), and any `.pdb`, `.dSYM`, linker map files or other debug symbol files.
- Credentials, tokens, `.env` files, private keys, or configuration that points at internal systems.
- Local paths (for example `C:\Users\<name>\...`), machine names, internal hostnames.
- Prices or rates, client personal data, internal documents. This applies to the repository history as well.

## Shipping binaries

- Build releases from a clean checkout with `--locked`.
- If a program is distributed as a binary, publish the binary as a release artifact separate from the source when that
  is the relevant model. The package includes `LICENSE`; the MIT License requires it in copies.
- Third-party dependencies keep their own licenses. When you ship a binary, include the notices those licenses require
  (most MIT/Apache-2.0 crates require keeping their copyright and license text). `cargo deny check licenses` lists
  which licenses are present.

<!-- template-only:start -->
## Public repository access (Ferrule)

Ferrule is public and its GitHub template flag is off. That removes the **Use this template** button, not public access
or the ability to clone or fork.

The [new-program generator](NEW-PROGRAM.md) defaults to copying committed files into a fresh local Git history. Use
`--local-only --source-dir .` from a Ferrule checkout to avoid GitHub entirely. Use `--method template --create-remote`
only with a different source that is already a GitHub template. The generator keeps `LICENSE` and never pushes.

Owner reference: `gh repo edit dummJo/ferrule --template=false` turns the flag off. No action is needed while it is off.
<!-- template-only:end -->
