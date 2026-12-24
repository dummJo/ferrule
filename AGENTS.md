# Agent rules for this workspace

- Before using `rust-anything` or REA (`morluto/rea`), run `cargo xtask upstream`. If it reports CHECK,
  read the upstream changelog, upgrade, and bump the pin. Do not rely on remembered flags or tool names; read
  `rust-anything --help` and the upstream docs of the installed version.
- Before finishing a change: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  `cargo xtask license`, `cargo xtask guard`.
- Repository tooling is Rust and lives in `xtask/` (`cargo xtask --help`). Do not add scripts in other languages.
- Keep logic in `starter-core`; keep the CLI a thin shell. No `unsafe` (forbidden by workspace lint), no `unwrap`/`expect` outside tests.
- REA is for software you own or are authorized to analyze. See `docs/TOOLS.md`.
- Do not commit secrets. `.env` is ignored; commit `.env.example` only.
