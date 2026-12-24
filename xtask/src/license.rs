// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! Check that this workspace keeps the proprietary license and has not slipped back to MIT.
//!
//! Checked: `LICENSE` exists, is the `DummVinci` Proprietary License, holds its key clauses and no MIT text; the root
//! manifest uses `license-file = "LICENSE"` and no SPDX `license = ...`; every crate inherits it.
//!
//! Changing the license away from this one needs a decision by dummJo; do not "fix" this check to allow MIT.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::util::{crate_directories, literal_regex, relative};

/// First line of `LICENSE`.
pub const TITLE: &str = "DummVinci Proprietary License (Written Permission Required)";

/// (what, phrase) pairs; the phrases are matched case-insensitively against `LICENSE`.
pub const KEY_CLAUSES: [(&str, &str); 9] = [
    ("written permission", "prior written permission"),
    ("no implied permission", "no permission is implied"),
    (
        "reverse engineering",
        "reverse engineer, decompile, disassemble",
    ),
    (
        "mandatory law exception",
        "cannot be waived or restricted by contract",
    ),
    ("GitHub platform rights", "github's terms of service"),
    ("third-party licenses", "third-party components"),
    ("prior versions", "prior versions"),
    ("termination", "ends automatically"),
    ("no warranty", "without warranty of any kind"),
];

const MIT_MARKERS: [&str; 2] = ["MIT License", "Permission is hereby granted"];

static SPDX: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"(?m)^\s*license\s*="));
static SPDX_MIT: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r#"(?m)^\s*license\s*=\s*"MIT""#));
static WORKSPACE_FILE: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r#"(?m)^\s*license-file\s*=\s*"LICENSE"\s*$"#));
static CRATE_FILE: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"(?m)^\s*license-file\.workspace\s*=\s*true\s*$"));

fn text_problems(text: &str, out: &mut Vec<String>) {
    // Clauses may wrap across lines.
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for marker in MIT_MARKERS.iter().filter(|m| flat.contains(**m)) {
        out.push(format!("LICENSE contains MIT text: '{marker}'"));
    }
    if !flat.starts_with(TITLE) {
        out.push(format!("LICENSE does not start with the title '{TITLE}'"));
    }
    let low = flat.to_lowercase();
    for (what, phrase) in KEY_CLAUSES
        .iter()
        .filter(|(_, phrase)| !low.contains(phrase))
    {
        out.push(format!("LICENSE is missing the {what} clause ('{phrase}')"));
    }
}

fn manifest_problems(rel: &str, text: &str, workspace: bool, out: &mut Vec<String>) {
    if SPDX_MIT.is_match(text) {
        out.push(format!(
            "{rel}: license = \"MIT\" is not allowed; use license-file"
        ));
    } else if SPDX.is_match(text) {
        out.push(format!(
            "{rel}: SPDX `license = ...` is not allowed; use license-file"
        ));
    }
    if workspace && !WORKSPACE_FILE.is_match(text) {
        out.push(format!(
            "{rel}: [workspace.package] needs license-file = \"LICENSE\""
        ));
    }
    if !workspace && !CRATE_FILE.is_match(text) {
        out.push(format!("{rel}: needs license-file.workspace = true"));
    }
}

/// All license policy violations under `root`. Empty means OK.
#[must_use]
pub fn problems(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    match fs::read_to_string(root.join("LICENSE")) {
        Ok(text) => text_problems(&text, &mut out),
        Err(e) => out.push(format!("LICENSE is missing or unreadable: {e}")),
    }
    match fs::read_to_string(root.join("Cargo.toml")) {
        Ok(text) => manifest_problems("Cargo.toml", &text, true, &mut out),
        Err(e) => out.push(format!("Cargo.toml is missing or unreadable: {e}")),
    }
    for manifest in crate_directories(root)
        .iter()
        .map(|d| d.join("Cargo.toml"))
        .filter(|m| m.is_file())
    {
        let rel = relative(root, &manifest);
        match fs::read_to_string(&manifest) {
            Ok(text) => manifest_problems(&rel, &text, false, &mut out),
            Err(e) => out.push(format!("{rel}: cannot read: {e}")),
        }
    }
    out
}

/// Print the problems under `root`. Returns whether there were none.
#[must_use]
pub fn report(root: &Path) -> bool {
    let found = problems(root);
    for problem in &found {
        println!("license policy: {problem}");
    }
    if found.is_empty() {
        println!("license policy: OK");
    }
    found.is_empty()
}
