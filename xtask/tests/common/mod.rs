// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! Helpers shared by the test files.
#![allow(dead_code, reason = "each test file uses its own part")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use regex::Regex;
use xtask::util::{canonical, relative, walk};

/// Local output and editor state, absent from a fresh clone.
pub const SKIP: [&str; 4] = [".git", "target", "dist-out", ".serena"];

pub fn root() -> PathBuf {
    canonical(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()).unwrap()
}

/// Text of a file in this checkout.
pub fn read(rel: &str) -> String {
    read_at(&root(), rel)
}

pub fn read_at(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// Every file of a checkout without [`SKIP`].
pub fn files(root: &Path) -> Vec<PathBuf> {
    let mut found = walk(root, &SKIP).unwrap();
    found.retain(|p| p.is_file() && p.file_name().is_some_and(|n| n != ".git"));
    found
}

pub fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub fn append(root: &Path, rel: &str, text: &str) {
    write(root, rel, &(read_at(root, rel) + text));
}

pub fn replace(root: &Path, rel: &str, old: &str, new: &str) {
    let text = read_at(root, rel);
    assert!(text.contains(old), "{rel} does not contain {old:?}");
    write(root, rel, &text.replace(old, new));
}

/// Copy the files of this checkout below `parts` (all when empty) to `dest`.
pub fn copy_checkout(dest: &Path, parts: &[&str]) {
    let root = root();
    for path in files(&root) {
        let rel = relative(&root, &path);
        let wanted = |p: &&str| rel == **p || rel.starts_with(&format!("{p}/"));
        if parts.is_empty() || parts.iter().any(wanted) {
            let to = dest.join(&rel);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(&path, to).unwrap();
        }
    }
}

/// Run the built tooling.
pub fn xtask(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .output()
        .unwrap()
}

pub fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

pub fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

/// Text on one line with single spaces.
pub fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Directories of the program's crates, relative to `root`.
pub fn crates(root: &Path) -> Vec<String> {
    let dirs = xtask::util::subdirectories(&root.join("crates"));
    dirs.iter().map(|d| relative(root, d)).collect()
}
