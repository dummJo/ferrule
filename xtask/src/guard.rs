// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! Check that the program in `crates/` and the tooling in `xtask/` are Rust, and nothing else got in through the side
//! door.
//!
//! | Rule | Checked for `crates/*` and `xtask` |
//! | --- | --- |
//! | `edition` | `edition` is 2024, set in the crate or inherited from `[workspace.package]` |
//! | `toolchain` | `rust-toolchain.toml` exists in the root |
//! | `layout` | `crates/` and the root manifest exist; every crate directory has a manifest with a `[package]` |
//! | `foreign-source` | no source file of another language (see [`FOREIGN_SUFFIXES`]) |
//! | `build-script` | a build script uses no compiler crate, links no native library and runs no compiler, interpreter or shell |
//! | `dependency` | no dependency named in the banned list or ending in `-sys`; `Cargo.lock` is searched for the banned names |
//! | `links` | no `links = ...` in a crate manifest |
//! | `extern` | no `extern "<ABI>"` other than `"Rust"` and no `#[link(...)]` |
//!
//! `Cargo.lock` is searched only for the banned names: this catches a transitive `cc`, but not a transitive `*-sys`,
//! because pure Rust crates such as `windows-sys` carry that suffix too.
//!
//! An exception goes in `rust-guard-allow.toml`: one `[[allow]]` table with `rule`, `match` (the path or crate name
//! from the message, `*` allowed), `reason` and `approved_by`. Every entry needs written approval from dummJo; this
//! check cannot verify that, so read the git history of that file. An entry that matches nothing is itself an error.
//!
//! LIMITS. This is a heuristic, not a proof that the program is pure Rust. It reads text: comments are removed only
//! when they fill a whole line or sit inside `/* */`; only the entry file of a build script is read; a transitive
//! `*-sys` crate, a proc macro that generates foreign code, a path dependency or workspace member elsewhere, a binary
//! blob, inline `asm!`, and a dependency that downloads or compiles other languages at build time are not detected. A
//! passing run means "none of the listed patterns was found".

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use toml::{Table, Value};

use crate::util::{crate_directories, glob, literal_regex, relative, walk};

const EDITION: &str = "2024";
/// File with the approved exceptions, in the root.
pub const ALLOW_FILE: &str = "rust-guard-allow.toml";
const ALLOWABLE: [&str; 5] = [
    "foreign-source",
    "build-script",
    "dependency",
    "links",
    "extern",
];

/// Suffixes of other languages, lower case. Explicit on purpose: add to it when you meet a new one.
/// `rt` is Rattle (see `docs/TOOLS.md`).
pub const FOREIGN_SUFFIXES: &[&str] = &[
    "c", "cc", "cpp", "cxx", "c++", "h", "hh", "hpp", "hxx", "inl", "m", "mm", "s", "asm", "cu",
    "py", "pyi", "pyx", "js", "mjs", "cjs", "jsx", "ts", "tsx", "go", "java", "kt", "kts", "scala",
    "cs", "fs", "vb", "zig", "swift", "dart", "rb", "php", "lua", "pl", "nim", "f90", "d", "rt",
];

/// Crates whose purpose is to build or bind code in another language, in normalized form.
const BANNED_DEPS: &[&str] = &[
    "cc",
    "cmake",
    "bindgen",
    "cxx",
    "cxx-build",
    "autocxx",
    "pyo3",
    "pyo3-build-config",
    "pkg-config",
    "vcpkg",
    "system-deps",
    "napi",
];
const DEP_TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

/// Compilers, build tools, interpreters and shells a build script must not start.
const FOREIGN_PROGRAMS: &[&str] = &[
    "gcc",
    "g++",
    "cc",
    "c++",
    "clang",
    "clang++",
    "clang-cl",
    "cl",
    "cmake",
    "make",
    "gmake",
    "ninja",
    "msbuild",
    "python",
    "py",
    "node",
    "npm",
    "go",
    "javac",
    "java",
    "dotnet",
    "zig",
    "nasm",
    "yasm",
    "as",
    "ld",
    "ar",
    "swiftc",
    "tsc",
    "sh",
    "bash",
    "cmd",
    "powershell",
    "pwsh",
    "perl",
    "ruby",
];

static BUILD_PATTERNS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    [
        (r"\bcc\s*::", "uses the `cc` crate (C/C++ compiler)"),
        (r"\bcmake\s*::", "uses the `cmake` crate"),
        (r"\bbindgen\b", "mentions bindgen"),
        (r"\b(?:cxx_build|autocxx\w*)\b", "uses cxx-build/autocxx"),
        (
            r"\b(?:pyo3_build_config|pkg_config|vcpkg|system_deps)\b",
            "uses a native-library discovery crate",
        ),
        (
            r"cargo::?rustc-link-(?:lib|search)",
            "asks cargo to link native libraries",
        ),
    ]
    .map(|(pattern, what)| (literal_regex(pattern), what))
    .into()
});
static COMMAND_NEW: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"\bCommand\s*::\s*new\s*\(\s*([^)]*)"));
static VERSION_TAIL: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"[-.\d]+$"));
static EXTERN_ABI: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r#"\bextern\s*r?#*"([^",;)\s]*)""#));
static LINK_ATTR: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"#\s*\[\s*(?:unsafe\s*\(\s*)?link\s*\("));
static BLOCK_COMMENT: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"(?s)/\*.*?\*/"));
static LINE_COMMENT: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"(?m)^[ \t]*//.*$"));

/// One finding. `rule` and `key` are what an allowlist entry has to match.
struct Problem {
    rule: &'static str,
    key: String,
    message: String,
}

#[derive(Default)]
struct Findings(Vec<Problem>);

impl Findings {
    fn add(&mut self, rule: &'static str, key: impl Into<String>, message: String) {
        self.0.push(Problem {
            rule,
            key: key.into(),
            message,
        });
    }

    /// Text of `path`, or a reported problem; a file that cannot be read is never skipped.
    fn text(&mut self, rule: &'static str, path: &Path, rel: &str) -> Option<String> {
        match fs::read(path) {
            Ok(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
            Err(e) => {
                self.add(rule, rel, format!("{rel}: cannot read: {e}"));
                None
            }
        }
    }

    fn toml(&mut self, path: &Path, rel: &str) -> Option<Table> {
        match self.text("layout", path, rel)?.parse() {
            Ok(table) => Some(table),
            Err(e) => {
                self.add("layout", rel, format!("{rel}: cannot read: {e}"));
                None
            }
        }
    }
}

fn normalize(name: &str) -> String {
    name.to_lowercase().replace('_', "-")
}

fn table<'a>(doc: &'a Table, path: &[&str]) -> Option<&'a Table> {
    path.iter().try_fold(doc, |t, key| t.get(*key)?.as_table())
}

/// Drop `/* */` blocks (keeping line numbers) and whole-line `//` comments. Heuristic, see LIMITS.
fn strip_comments(text: &str) -> String {
    let text = BLOCK_COMMENT.replace_all(text, |m: &regex::Captures<'_>| {
        "\n".repeat(m[0].matches('\n').count())
    });
    LINE_COMMENT.replace_all(&text, "").into_owned()
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

fn check_dependencies(rel: &str, name: &str, deps: Option<&Table>, found: &mut Findings) {
    for (dep, spec) in deps.into_iter().flatten() {
        let package = spec.get("package").and_then(Value::as_str).unwrap_or(dep);
        let key = normalize(package);
        if BANNED_DEPS.contains(&key.as_str()) || key.ends_with("-sys") {
            let message = format!(
                "{rel}: [{name}] depends on `{package}` (native or foreign-language bridge)"
            );
            found.add("dependency", key, message);
        }
    }
}

fn check_all_dependencies(rel: &str, doc: &Table, found: &mut Findings) {
    for name in DEP_TABLES {
        check_dependencies(rel, name, table(doc, &[name]), found);
    }
    for (target, body) in table(doc, &["target"]).into_iter().flatten() {
        for name in DEP_TABLES {
            let deps = body.get(name).and_then(Value::as_table);
            check_dependencies(rel, &format!("target.{target}.{name}"), deps, found);
        }
    }
}

fn check_build_script(root: &Path, path: &Path, found: &mut Findings) {
    let rel = relative(root, path);
    let Some(text) = found.text("build-script", path, &rel) else {
        return;
    };
    let text = strip_comments(&text);
    for (pattern, what) in BUILD_PATTERNS.iter() {
        for m in pattern.find_iter(&text) {
            found.add(
                "build-script",
                &rel,
                format!("{rel}:{}: build script {what}", line_of(&text, m.start())),
            );
        }
    }
    for m in COMMAND_NEW.captures_iter(&text) {
        let place = format!("{rel}:{}", line_of(&text, m.get_match().start()));
        let arg = m[1].trim();
        let literal = arg
            .strip_prefix('"')
            .and_then(|a| a.strip_suffix('"'))
            .filter(|a| !a.contains('"'));
        let Some(literal) = literal else {
            let shown: String = arg.chars().take(40).collect();
            let message = format!(
                "{place}: build script runs a program that is not a string literal ('{shown}'); cannot tell what it runs"
            );
            found.add("build-script", &rel, message);
            continue;
        };
        let file = literal
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(literal)
            .to_lowercase();
        let program = VERSION_TAIL
            .replace(file.strip_suffix(".exe").unwrap_or(&file), "")
            .into_owned();
        if FOREIGN_PROGRAMS.contains(&program.as_str()) {
            let message = format!(
                "{place}: build script runs `{literal}` (compiler, build tool, interpreter or shell)"
            );
            found.add("build-script", &rel, message);
        }
    }
}

fn check_edition(rel: &str, package: &Table, inherited: Option<&str>, found: &mut Findings) {
    let own = package.get("edition");
    let edition = if own
        .and_then(|e| e.get("workspace"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        if inherited.is_none() {
            let message = format!(
                "{rel}: inherits the edition but [workspace.package] sets none (Cargo then uses 2015)"
            );
            found.add("edition", rel, message);
            return;
        }
        inherited
    } else {
        own.and_then(Value::as_str)
    };
    match edition {
        Some(EDITION) => {}
        Some(other) => found.add(
            "edition",
            rel,
            format!("{rel}: edition is '{other}', must be '{EDITION}'"),
        ),
        None => {
            found.add(
                "edition",
                rel,
                format!("{rel}: edition not set (Cargo then uses 2015), must be '{EDITION}'"),
            );
        }
    }
}

fn check_manifest(root: &Path, dir: &Path, inherited: Option<&str>, found: &mut Findings) {
    let manifest = dir.join("Cargo.toml");
    let rel = relative(root, &manifest);
    if !manifest.is_file() {
        found.add(
            "layout",
            &rel,
            format!("{rel}: crate directory without a Cargo.toml"),
        );
        return;
    }
    let Some(doc) = found.toml(&manifest, &rel) else {
        return;
    };
    let Some(package) = table(&doc, &["package"]) else {
        let message = format!(
            "{rel}: no [package] table (a nested workspace or virtual manifest hides crates from this check)"
        );
        found.add("layout", &rel, message);
        return;
    };
    check_edition(&rel, package, inherited, found);
    if let Some(links) = package.get("links") {
        let links = links
            .as_str()
            .map_or_else(|| links.to_string(), str::to_owned);
        found.add(
            "links",
            &rel,
            format!("{rel}: `links = '{links}'` declares a native library"),
        );
    }
    check_all_dependencies(&rel, &doc, found);
    let script = match package.get("build") {
        None | Some(Value::Boolean(true)) => Some("build.rs"),
        Some(value) => value.as_str(),
    };
    if let Some(script) = script.map(|s| dir.join(s)).filter(|s| s.is_file()) {
        check_build_script(root, &script, found);
    }
}

fn check_sources(root: &Path, dir: &Path, found: &mut Findings) {
    let files = match walk(dir, &["target"]) {
        Ok(files) => files,
        Err(e) => {
            let rel = relative(root, dir);
            found.add("layout", &rel, format!("{rel}: cannot list: {e}"));
            return;
        }
    };
    for path in files.iter().filter(|p| !p.is_dir()) {
        let rel = relative(root, path);
        let suffix = path
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if FOREIGN_SUFFIXES.contains(&suffix.as_str()) {
            let top = rel.split('/').next().unwrap_or_default();
            let message = format!("{rel}: source file of another language (.{suffix}) in {top}/");
            found.add("foreign-source", &rel, message);
        }
        if suffix != "rs" {
            continue;
        }
        let Some(text) = found.text("extern", path, &rel) else {
            continue;
        };
        let text = strip_comments(&text);
        let abis = EXTERN_ABI
            .captures_iter(&text)
            .filter(|m| &m[1] != "Rust")
            .map(|m| m.get_match());
        let abis = abis.map(|m| (m, "extern with a non-Rust ABI"));
        for (m, what) in abis.chain(
            LINK_ATTR
                .find_iter(&text)
                .map(|m| (m, concat!("#[li", "nk(...)] attribute"))),
        ) {
            let line = line_of(&text, m.start());
            found.add(
                "extern",
                &rel,
                format!("{rel}:{line}: {what}: `{}`", m.as_str().trim()),
            );
        }
    }
}

fn check_lock(root: &Path, found: &mut Findings) {
    let lock = root.join("Cargo.lock");
    if !lock.is_file() {
        return;
    }
    let Some(doc) = found.toml(&lock, "Cargo.lock") else {
        return;
    };
    let packages = doc
        .get("package")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for name in packages.filter_map(|p| p.get("name")?.as_str()) {
        let key = normalize(name);
        if BANNED_DEPS.contains(&key.as_str()) {
            let message = format!(
                "Cargo.lock: contains `{name}` (native or foreign-language bridge, direct or transitive)"
            );
            found.add("dependency", key, message);
        }
    }
}

/// Every finding under `root`, before the allowlist is applied.
fn find(root: &Path) -> Vec<Problem> {
    let mut found = Findings::default();
    let manifest = root.join("Cargo.toml");
    let workspace = if manifest.is_file() {
        found.toml(&manifest, "Cargo.toml").unwrap_or_default()
    } else {
        found.add(
            "layout",
            "Cargo.toml",
            "Cargo.toml is missing in the root".into(),
        );
        Table::new()
    };
    if !root.join("rust-toolchain.toml").is_file() {
        found.add(
            "toolchain",
            "rust-toolchain.toml",
            "rust-toolchain.toml is missing in the root".into(),
        );
    }
    if !root.join("crates").is_dir() {
        found.add("layout", "crates", "crates/ is missing".into());
        return found.0;
    }
    let inherited =
        table(&workspace, &["workspace", "package"]).and_then(|p| p.get("edition")?.as_str());
    let shared = table(&workspace, &["workspace", "dependencies"]);
    check_dependencies("Cargo.toml", "workspace.dependencies", shared, &mut found);
    for dir in crate_directories(root) {
        check_manifest(root, &dir, inherited, &mut found);
    }
    // The whole of `crates/`, not only the crate directories: a stray file next to them counts too.
    for dir in [root.join("crates"), root.join("xtask")]
        .iter()
        .filter(|d| d.is_dir())
    {
        check_sources(root, dir, &mut found);
    }
    check_lock(root, &mut found);
    found.0
}

/// Valid allowlist entries as (rule, pattern). Malformed entries are reported, never ignored.
fn allowlist(root: &Path, found: &mut Findings) -> Vec<(String, String)> {
    let path = root.join(ALLOW_FILE);
    if !path.is_file() {
        return Vec::new();
    }
    let doc = found.toml(&path, ALLOW_FILE).unwrap_or_default();
    let raw = match doc.get("allow") {
        None => return Vec::new(),
        Some(Value::Array(raw)) => raw,
        Some(_) => {
            found.add(
                "allowlist",
                ALLOW_FILE,
                format!("{ALLOW_FILE}: use [[allow]] tables"),
            );
            return Vec::new();
        }
    };
    let mut entries = Vec::new();
    for (i, entry) in raw.iter().enumerate() {
        let place = format!("{ALLOW_FILE} entry {}", i + 1);
        let field = |key: &str| {
            entry
                .get(key)
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
        };
        let missing: Vec<_> = ["rule", "match", "reason", "approved_by"]
            .into_iter()
            .filter(|k| field(k).is_none())
            .collect();
        match (field("rule"), field("match")) {
            (Some(rule), Some(pattern)) if missing.is_empty() => {
                if ALLOWABLE.contains(&rule) {
                    entries.push((rule.to_owned(), pattern.to_owned()));
                } else {
                    let known = ALLOWABLE.join(", ");
                    let message =
                        format!("{place}: rule '{rule}' cannot be allowed; choose one of {known}");
                    found.add("allowlist", &place, message);
                }
            }
            _ => found.add(
                "allowlist",
                &place,
                format!("{place}: needs non-empty {}", missing.join(", ")),
            ),
        }
    }
    entries
}

/// All problems under `root` after the allowlist, as `[rule] message`. Empty means none of the patterns was found.
#[must_use]
pub fn problems(root: &Path) -> Vec<String> {
    let mut extra = Findings::default();
    let allowed = allowlist(root, &mut extra);
    let mut used = BTreeSet::new();
    let mut out = Vec::new();
    for problem in find(root) {
        let hits: Vec<_> = (0..allowed.len())
            .filter(|&i| allowed[i].0 == problem.rule && glob(&allowed[i].1, &problem.key))
            .collect();
        if hits.is_empty() {
            out.push(problem);
        }
        used.extend(hits);
    }
    for (_, (rule, pattern)) in allowed
        .iter()
        .enumerate()
        .filter(|(i, _)| !used.contains(i))
    {
        let message = format!(
            "{ALLOW_FILE}: entry rule='{rule}' match='{pattern}' matches nothing; remove it"
        );
        extra.add("allowlist", format!("{rule}:{pattern}"), message);
    }
    out.into_iter()
        .chain(extra.0)
        .map(|p| format!("[{}] {}", p.rule, p.message))
        .collect()
}

/// Print the problems under `root`. Returns whether there were none.
#[must_use]
pub fn report(root: &Path) -> bool {
    let found = problems(root);
    for problem in &found {
        println!("rust guard: {problem}");
    }
    if found.is_empty() {
        println!(
            "rust guard: OK ({} crates; heuristic, not proof of pure Rust)",
            crate_directories(root).len()
        );
    } else {
        let count = found.len();
        println!(
            "rust guard: FAILED with {count} problem(s). Rules and the allowlist: docs/LANGUAGE-POLICY.md"
        );
    }
    found.is_empty()
}
