# Distribution and reverse engineering

This repository is under the DummVinci Proprietary License (Written Permission Required), see `LICENSE`. This page
covers what to ship, what not to ship, and what the defensive build settings do and do not achieve.

## What protects the code, and what does not

Be clear about the limits first:

- **Published source code and Rust binaries can still be analyzed and reverse engineered.** Anyone who can read a
  public repository, or who receives a binary, can study it with ordinary tools. Nothing in this repository makes that
  impossible, and no build setting does.
- The hardening below only **raises the cost** of analysis and avoids leaking things by accident (local paths, debug
  symbols, credentials). It is not protection.
- Real protection comes from three things together:
  1. **The license**: use, copying and reverse engineering need prior written permission (`LICENSE`, sections 1-4).
  2. **Access control**: who can see the repository and who receives binaries. A public repository is visible to
     everyone; that is a choice, not a default to forget about.
  3. **Not shipping secrets to the client**: anything that must stay secret (keys, pricing logic, proprietary
     algorithms) stays on a server or in a private component the user never receives.

Do not add anti-debugging, anti-analysis, obfuscation, packers or similar code to this workspace. They break tooling,
trigger antivirus false positives, make bugs harder to fix, and do not change the conclusion above.

## Release build settings

Already set in `[profile.release]` of `Cargo.toml`:

| Setting | Effect |
| --- | --- |
| `strip = "symbols"` | removes the symbol table from the binary |
| `debug = false` | no debug info is generated for release builds |
| `lto = "thin"`, `codegen-units = 1` | smaller, more optimized code (a side effect, not a protection) |
| `panic = "abort"` | smaller binary, no unwinding; also no backtraces, so change it if you need to debug |

Local paths can still end up in a binary through panic messages and `file!()` locations, both for this workspace and
for dependencies under the Cargo registry. Measured once on the original template (Windows, MSVC, 2026-12-20): a plain
`cargo build --release --locked` binary contained the home directory path 46 times, all from dependency sources under
`.cargo\registry`; the same build with the remap below contained it 0 times and ran normally. The MSVC toolchain also
wrote a `<binary>.pdb` next to the release binary despite `debug = false`; it stays in `target/` and must not be
shipped. To keep your home directory out of a release binary, build with path
remapping, for example in bash on Windows (adjust the paths to your machine):

```sh
RUSTFLAGS="--remap-path-prefix=C:\Users\<you>=~" cargo build --release --locked
```

Then check the result before publishing it, e.g. count occurrences of your user name in the binary (0 is what you
want):

```sh
grep -a -c "<you>" target/release/<binary>
```

Setting `RUSTFLAGS` replaces flags from other sources (and changes the build cache key), so set it only for release
builds and keep the CI value (`-D warnings`) separate.

## Do not publish

- `target/` (it is in `.gitignore`), and any `.pdb`, `.dSYM`, linker map files or other debug symbol files.
- Credentials, tokens, `.env` files, private keys, or configuration that points at internal systems.
- Local paths (for example `C:\Users\<name>\...`), machine names, internal hostnames.
- Prices or rates, client personal data, internal documents. This applies to the repository history as well.

## Shipping binaries

- Build releases from a clean checkout with `--locked`.
- If a program is distributed as a binary, publish the binary as a release artifact separate from the source when that
  is the relevant model; giving someone a binary does not give them the source or any permission beyond what is
  granted to them in writing.
- Third-party dependencies keep their own licenses. When you ship a binary, include the notices those licenses require
  (most MIT/Apache-2.0 crates require keeping their copyright and license text). `cargo deny check licenses` lists
  which licenses are present.

<!-- template-only:start -->
## GitHub template status

Ferrule by DummVinci is public but is not marked as a GitHub template. The GitHub template flow of
`scripts/new-from-starter.py` stops at preflight against `dummJo/ferrule`. If you have permission to copy the checkout,
see the explicit offline trial in [the generator guide](NEW-PROGRAM.md). Public visibility does not grant permission
beyond the terms of [LICENSE](../LICENSE).
<!-- template-only:end -->
