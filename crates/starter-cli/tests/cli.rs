// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! End to end check of the compiled binary.

use std::process::Command;

fn starter() -> Command {
    Command::new(env!("CARGO_BIN_EXE_starter"))
}

#[test]
fn prints_greeting() {
    let out = starter().arg("Jo").output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "Hello, Jo!");
}

#[test]
fn fails_on_blank_name() {
    let out = starter().arg(" ").output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("name must not be empty"));
}
