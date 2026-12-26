// Copyright (c) 2026 dummJo / DummVinci. MIT licensed, see LICENSE and NOTICE.
//! Check that this workspace keeps the MIT License and the copyright line of its author.
//!
//! Checked: `LICENSE` is the unchanged MIT text and holds the line in [`COPYRIGHT_LINE`]; the root manifest says
//! `license = "MIT"`; every crate inherits it. The MIT License requires every copy to keep that line, so a program
//! made from this workspace keeps it too. Its author may add a copyright line of their own next to it.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::util::{crate_directories, literal_regex, relative};

/// First line of `LICENSE`.
pub const TITLE: &str = "MIT License";

/// The line that `LICENSE` must hold here and in every program made from this workspace.
pub const COPYRIGHT_LINE: &str = concat!("Copyright", " (c) 2026 dummJo");

/// The paragraphs of the MIT License after the copyright lines, compared without regard to line breaks.
pub const TERMS: [&str; 3] = [
    "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated \
     documentation files (the \"Software\"), to deal in the Software without restriction, including without \
     limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the \
     Software, and to permit persons to whom the Software is furnished to do so, subject to the following \
     conditions:",
    "The above copyright notice and this permission notice shall be included in all copies or substantial portions \
     of the Software.",
    "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED \
     TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL \
     THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF \
     CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER \
     DEALINGS IN THE SOFTWARE.",
];

static WORKSPACE: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r#"(?m)^\s*license\s*=\s*"MIT"\s*$"#));
static MEMBER: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"(?m)^\s*license\.workspace\s*=\s*true\s*$"));
static LICENSE_FILE: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"(?m)^\s*license-file\b"));

fn text_problems(text: &str, out: &mut Vec<String>) {
    let mut lines = text.lines().map(str::trim_end);
    if lines.next() != Some(TITLE) {
        out.push(format!("LICENSE does not start with the title '{TITLE}'"));
    }
    let (holders, rest): (Vec<_>, Vec<_>) = lines.partition(|l| l.starts_with("Copyright "));
    if !holders.contains(&COPYRIGHT_LINE) {
        out.push(format!("LICENSE is missing the line '{COPYRIGHT_LINE}'"));
    }
    if !rest
        .iter()
        .flat_map(|l| l.split_whitespace())
        .eq(TERMS.iter().flat_map(|t| t.split_whitespace()))
    {
        out.push("LICENSE does not hold the unchanged MIT text".into());
    }
}

fn manifest_problems(rel: &str, text: &str, workspace: bool, out: &mut Vec<String>) {
    if LICENSE_FILE.is_match(text) {
        out.push(format!(
            "{rel}: license-file is not allowed; use license = \"MIT\""
        ));
    }
    if workspace && !WORKSPACE.is_match(text) {
        out.push(format!(
            "{rel}: [workspace.package] needs license = \"MIT\""
        ));
    }
    if !workspace && !MEMBER.is_match(text) {
        out.push(format!("{rel}: needs license.workspace = true"));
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
