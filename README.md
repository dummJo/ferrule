# Ferrule by DummVinci

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/art/hero-dark.svg">
  <img src="assets/art/hero-light.svg" width="1280" height="400"
       alt="Three copper strands gathered into a blue crimped sleeve beside the Ferrule wordmark." fetchpriority="high">
</picture>

[Light banner SVG](assets/art/hero-light.svg?raw=true) · [Dark banner SVG](assets/art/hero-dark.svg?raw=true)

A tidy Rust workspace for starting new programs. Ferrule is a starter, not a finished program.
The repository is public and not open source. Read the [license](#license) before using the workspace.

## Workspace

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/art/architecture-dark.svg">
  <img src="assets/art/architecture-light.svg" width="1280" height="592"
       alt="Workspace map: the starter CLI calls the core library; CI runs Cargo and Python checks.">
</picture>

[Light workspace SVG](assets/art/architecture-light.svg?raw=true) ·
[Dark workspace SVG](assets/art/architecture-dark.svg?raw=true)

- [`starter-core`](crates/starter-core) holds the logic and typed errors, with unit tests.
- [`starter-cli`](crates/starter-cli) builds the thin `starter` binary and tests the built executable.
- [`Cargo.toml`](Cargo.toml) sets Rust 1.97 as the minimum, forbids `unsafe_code`, and shares lints across the workspace.
- [CI](.github/workflows/ci.yml) checks formatting, Clippy, the minimum Rust version, dependency policy, Python tests,
  and the license policy. It runs Rust tests on Ubuntu, Windows and macOS.
- The [weekly upstream workflow](.github/workflows/upstream-watch.yml) checks the developer tools pinned in
  [`upstream.json`](upstream.json).

## Work from an authorized checkout

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/art/flow-dark.svg">
  <img src="assets/art/flow-light.svg" width="1280" height="490"
       alt="Workflow: check written permission, work in an authorized checkout, run the CLI, then run local checks.">
</picture>

[Light workflow SVG](assets/art/flow-light.svg?raw=true) · [Dark workflow SVG](assets/art/flow-dark.svg?raw=true)

1. Confirm that your written permission covers what you plan to do.
2. From an authorized checkout, run the example CLI. It prints `Hello, Jo!`:

   ```sh
   cargo run -p starter-cli --locked \
     -- Jo
   ```

3. Keep program logic in the core crate and command-line input/output in the CLI. Run the checks below.

The public [`dummJo/ferrule`](https://github.com/dummJo/ferrule) repository is not a GitHub template.
The generator's GitHub template flow is unavailable from this remote. Its explicit offline trial is described in
[the generator guide](docs/NEW-PROGRAM.md) and requires permission to copy the checkout.

## Local checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets \
  --all-features --locked -- -D warnings
cargo test --workspace \
  --all-features --locked
python scripts/license_policy.py
python -m unittest discover \
  -s scripts -p "test_*.py"
cargo deny check
```

Cargo uses the stable toolchain selected by `rust-toolchain.toml`. The scripts use Python 3. The dependency check
requires [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny) and reads [`deny.toml`](deny.toml).

## License

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/art/license-dark.svg">
  <img src="assets/art/license-light.svg" width="1280" height="409"
       alt="License summary: public visibility is not permission to use the code; ask dummJo in writing.">
</picture>

[Light license SVG](assets/art/license-light.svg?raw=true) · [Dark license SVG](assets/art/license-dark.svg?raw=true)

Ferrule uses the [DummVinci Proprietary License (Written Permission Required)](LICENSE).
Copyright (c) 2026 dummJo. The license text is authoritative.

- Using, copying, modifying or distributing Ferrule requires prior written permission from dummJo, subject to the
  exceptions in the license. Permission names the recipient, scope and period.
- Contact dummJo through the [GitHub profile](https://github.com/dummJo). Do not post confidential information in
  public issues or discussions.
- The license does not remove rights that cannot be waived or the rights to view and fork within GitHub under its
  Terms of Service. Third-party components keep their own licenses.
- Earlier versions published under MIT and copies already received under that license retain those terms. The last
  MIT commit on this history is `f7b2c2c`; `0843b72` introduced the proprietary license.

## Guides

- [Branding and the standalone Ferrule mark](docs/BRANDING.md)
- [New program generator and its limits](docs/NEW-PROGRAM.md)
- [Distribution](docs/DISTRIBUTION.md)
- [Known issues](docs/KNOWN-ISSUES.md)
- [Tracked developer tools](docs/TOOLS.md)
