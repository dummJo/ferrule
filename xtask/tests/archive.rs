// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! The committed source archive, independent of edits in the working tree.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::io::Cursor;
use std::path::Path;
use std::process::Command;
use std::{env, fs};

use common::{root, stderr};

/// A command without this repository's Git environment, e.g. inside a hook.
fn command(program: &str, dir: &Path) -> Command {
    let mut command = Command::new(program);
    command.current_dir(dir);
    for (key, _) in env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
    command
}

fn git(args: &[&str]) -> Vec<u8> {
    let out = command("git", &root()).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", stderr(&out));
    out.stdout
}

/// Slow: export `HEAD` and build only the extracted source.
#[test]
fn archive_builds() {
    let dir = tempfile::tempdir().unwrap();
    let extracted = dir.path().join("extracted");
    let archive = git(&["archive", "--format=zip", "HEAD"]);
    zip::ZipArchive::new(Cursor::new(archive))
        .unwrap()
        .extract(&extracted)
        .unwrap();
    let tracked = String::from_utf8(git(&["ls-tree", "--name-only", "HEAD"])).unwrap();
    for name in [".github", "AGENTS.md", "CLAUDE.md", "upstream.json"] {
        assert!(tracked.lines().any(|t| t == name), "{name} is not tracked");
        assert!(!extracted.join(name).exists(), "{name} is in the archive");
    }
    for name in [
        "LICENSE",
        "README.md",
        "SECURITY.md",
        "Cargo.toml",
        "Cargo.lock",
    ] {
        assert_eq!(
            fs::read(extracted.join(name)).unwrap(),
            git(&["show", &format!("HEAD:{name}")]),
            "{name}"
        );
    }
    assert!(extracted.join("crates").is_dir());
    let build = command("cargo", &extracted)
        .args(["build", "--locked"])
        .env("CARGO_TARGET_DIR", dir.path().join("target"))
        .output()
        .unwrap();
    assert!(build.status.success(), "{}", stderr(&build));
}
