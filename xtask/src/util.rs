// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! Small helpers shared by the commands.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, io, thread};

use anyhow::{Context, Result, bail};
use regex::Regex;
use sha2::{Digest, Sha256};

/// Compile a pattern that is a literal in this crate.
///
/// # Panics
///
/// Panics when the pattern is invalid, which is a bug in this crate that every test run would show.
#[must_use]
pub fn literal_regex(pattern: &str) -> Regex {
    #[expect(
        clippy::expect_used,
        reason = "the patterns are constants of this crate, not input"
    )]
    Regex::new(pattern).expect("built-in pattern")
}

/// The checkout this tooling belongs to.
///
/// # Errors
///
/// Fails when neither cargo's environment nor the current directory leads to a workspace.
pub fn workspace_root() -> Result<PathBuf> {
    // Read at run time: `env!` would bake a local path into the binary.
    if let Some(root) = env::var_os("CARGO_MANIFEST_DIR")
        .and_then(|d| Path::new(&d).parent().map(Path::to_path_buf))
    {
        return Ok(root);
    }
    let here = env::current_dir()?;
    match here
        .ancestors()
        .find(|d| d.join("xtask/Cargo.toml").is_file())
    {
        Some(root) => Ok(root.to_path_buf()),
        None => bail!("run this as `cargo xtask` inside the workspace"),
    }
}

/// `path` without links, `.` or `..`, and without the `\\?\` prefix Windows adds.
///
/// # Errors
///
/// Fails when `path` does not exist or cannot be read.
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
    let full = fs::canonicalize(path)?;
    let plain = full
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .filter(|s| s.as_bytes().get(1) == Some(&b':'));
    Ok(plain.map_or_else(|| full.clone(), PathBuf::from))
}

/// Read a UTF-8 file, naming it in the error.
///
/// # Errors
///
/// Fails when the file cannot be read or is not UTF-8.
pub fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
}

/// `path` relative to `root`, with forward slashes on every platform.
#[must_use]
pub fn relative(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Everything below `root` in a stable order, without following links or entering directories named in `skip`.
///
/// # Errors
///
/// Fails when a directory cannot be listed.
pub fn walk(root: &Path, skip: &[&str]) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                if skip.iter().any(|s| entry.file_name() == *s) {
                    continue;
                }
                pending.push(entry.path());
            }
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

/// Direct subdirectories of `dir`, sorted. Empty when `dir` cannot be listed.
#[must_use]
pub fn subdirectories(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut dirs: Vec<_> = entries.map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs
}

/// The crate directories of the workspace: `crates/*`, then `xtask`.
#[must_use]
pub fn crate_directories(root: &Path) -> Vec<PathBuf> {
    let mut dirs = subdirectories(&root.join("crates"));
    dirs.extend(Some(root.join("xtask")).filter(|d| d.is_dir()));
    dirs
}

/// Whole-string match where `*` stands for any run of characters, `/` included. Case-sensitive.
#[must_use]
pub fn glob(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<_> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

/// Lowercase hexadecimal SHA-256.
#[must_use]
pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            // Writing to a String cannot fail.
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// Standard output of `command` if it starts and ends within `limit`, with whether it succeeded.
#[must_use]
pub fn output_within(command: &mut Command, limit: Duration) -> Option<(bool, String)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut text = Vec::new();
        // A read error only shortens the text; the caller treats that as "no version found".
        let _ = io::copy(&mut pipe, &mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    let end = Instant::now() + limit;
    loop {
        match child.try_wait().ok()? {
            Some(status) => return Some((status.success(), reader.join().ok()?)),
            None if Instant::now() >= end => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => thread::sleep(Duration::from_millis(20)),
        }
    }
}
