// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! Repository tooling, run as `cargo xtask <command>`. It is not part of the program and is never shipped.
//!
//! The crate lives outside `crates/` so that plain `cargo build` does not touch it and the packager cannot pick it up.

pub mod guard;
pub mod license;
pub mod package;
pub mod upstream;
pub mod util;

// template-only:start
pub mod generate;
// template-only:end
