// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! The language guard: this checkout passes, and each rule fails on a throwaway copy.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::fs;
use std::path::Path;

use common::{copy_checkout, crates, root, stderr, stdout, xtask};
use tempfile::TempDir;
use xtask::guard::{ALLOW_FILE, FOREIGN_SUFFIXES, problems};
use xtask::util::{relative, walk};

// Assembled, because the guard also reads this file.
const EXTERN: &str = concat!("ext", "ern");
const LINK: &str = concat!("#[li", "nk(name = \"z\")]");

/// A copy of the files the guard reads.
struct Copy {
    dir: TempDir,
    /// First crate, e.g. `crates/x-cli`.
    krate: String,
}

impl Copy {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let parts = [
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            ALLOW_FILE,
            "crates",
            "xtask",
        ];
        copy_checkout(dir.path(), &parts);
        // A program may have approved exceptions of its own. The rules are tested without them; the test on this
        // checkout covers the real files.
        common::write(dir.path(), ALLOW_FILE, "");
        common::write(dir.path(), "Cargo.lock", "version = 4\n");
        let krate = crates(dir.path()).remove(0);
        Self { dir, krate }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, rel: &str, text: &str) {
        common::write(self.root(), rel, text);
    }

    fn append(&self, rel: &str, text: &str) {
        common::append(self.root(), rel, text);
    }

    fn replace(&self, rel: &str, old: &str, new: &str) {
        common::replace(self.root(), rel, old, new);
    }

    fn manifest(&self) -> String {
        format!("{}/Cargo.toml", self.krate)
    }

    /// Some Rust source of the program.
    fn source(&self) -> String {
        let files = walk(&self.root().join("crates"), &[]).unwrap();
        let file = files
            .iter()
            .find(|p| p.extension().is_some_and(|x| x == "rs"))
            .unwrap();
        relative(self.root(), file)
    }

    fn build_script(&self, text: &str) {
        self.write(&format!("{}/build.rs", self.krate), text);
    }

    fn depend(&self, manifest: &str, table: &str, line: &str) {
        let header = format!("[{table}]");
        if common::read_at(self.root(), manifest).contains(&header) {
            self.replace(manifest, &header, &format!("{header}\n{line}"));
        } else {
            self.append(manifest, &format!("\n{header}\n{line}\n"));
        }
    }

    fn c_file(&self, name: &str) -> String {
        let rel = format!("{}/src/{name}", self.krate);
        self.write(&rel, "int f(void){return 1;}\n");
        rel
    }

    fn allow(&self, rule: &str, pattern: &str, reason: &str) {
        let old = fs::read_to_string(self.root().join(ALLOW_FILE)).unwrap_or_default();
        let entry = format!(
            "\n[[allow]]\nrule = \"{rule}\"\nmatch = \"{pattern}\"\nreason = \"{reason}\"\napproved_by = \"holder\"\n"
        );
        self.write(ALLOW_FILE, &(old + &entry));
    }

    #[track_caller]
    fn passes(&self) {
        assert_eq!(problems(self.root()), [""; 0]);
    }

    /// Some problem of `rule` holds every needle.
    #[track_caller]
    fn fails(&self, rule: &str, needles: &[&str]) -> Vec<String> {
        let found = problems(self.root());
        let tag = format!("[{rule}] ");
        let hit = |p: &String| p.starts_with(&tag) && needles.iter().all(|n| p.contains(n));
        assert!(
            found.iter().any(hit),
            "no [{rule}] with {needles:?} in {found:#?}"
        );
        found
    }
}

#[test]
fn this_checkout_and_the_copy_used_here_pass() {
    assert_eq!(problems(&root()), [""; 0]);
    Copy::new().passes();
}

#[test]
fn exit_codes() {
    let ok = xtask(&["guard"]);
    assert_eq!(ok.status.code(), Some(0), "{}", stdout(&ok));
    assert!(stdout(&ok).contains("heuristic, not proof"));

    let copy = Copy::new();
    copy.c_file("x.c");
    let bad = xtask(&["guard", "--root", copy.root().to_str().unwrap()]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(stdout(&bad).contains("FAILED") && stdout(&bad).contains("x.c"));

    let missing = copy.root().join("missing");
    let usage = xtask(&["guard", "--root", missing.to_str().unwrap()]);
    assert_eq!(usage.status.code(), Some(64));
    assert!(stderr(&usage).contains("not a directory"));
}

#[test]
fn inherited_edition() {
    let copy = Copy::new();
    copy.replace("Cargo.toml", "edition = \"2024\"", "edition = \"2021\"");
    copy.fails("edition", &["edition is '2021'", "2024"]);
    copy.replace("Cargo.toml", "edition = \"2021\"\n", "");
    copy.fails("edition", &["sets none"]);
}

#[test]
fn explicit_edition_of_one_crate() {
    let copy = Copy::new();
    copy.replace(
        &copy.manifest(),
        "edition.workspace = true",
        "edition = \"2021\"",
    );
    assert_eq!(copy.fails("edition", &["edition is '2021'"]).len(), 1);
    copy.replace(&copy.manifest(), "edition = \"2021\"\n", "");
    copy.fails("edition", &["edition not set", "2015"]);
}

#[test]
fn edition_cannot_be_allowed() {
    let copy = Copy::new();
    copy.replace("Cargo.toml", "edition = \"2024\"", "edition = \"2021\"");
    copy.allow("edition", "*", "x");
    copy.fails("allowlist", &["cannot be allowed"]);
    copy.fails("edition", &["edition is '2021'"]);
}

#[test]
fn missing_toolchain_file() {
    let copy = Copy::new();
    fs::remove_file(copy.root().join("rust-toolchain.toml")).unwrap();
    copy.fails("toolchain", &["rust-toolchain.toml is missing"]);
}

#[test]
fn layout() {
    let copy = Copy::new();
    fs::create_dir_all(copy.root().join("crates/orphan/src")).unwrap();
    copy.fails(
        "layout",
        &["crates/orphan/Cargo.toml: crate directory without a Cargo.toml"],
    );
    copy.write("crates/orphan/Cargo.toml", "[workspace]\nmembers = []\n");
    copy.fails("layout", &["no [package] table"]);
    copy.write("crates/orphan/Cargo.toml", "[package\n");
    copy.fails("layout", &["cannot read"]);
    fs::remove_dir_all(copy.root().join("crates")).unwrap();
    copy.fails("layout", &["crates/ is missing"]);
}

#[test]
fn one_c_file_is_one_problem() {
    let copy = Copy::new();
    copy.c_file("native.c");
    assert_eq!(
        copy.fails("foreign-source", &["native.c", "another language"])
            .len(),
        1
    );
}

#[test]
fn other_languages_deep_below_a_crate_and_in_the_tooling() {
    let copy = Copy::new();
    let mut names: Vec<_> = FOREIGN_SUFFIXES.iter().map(|s| format!("a.{s}")).collect();
    names.push("A.C".into());
    for dir in [
        format!("{}/tests/fixtures/deep", copy.krate),
        "xtask/src".into(),
    ] {
        for name in &names {
            copy.write(&format!("{dir}/{name}"), "x\n");
            copy.fails("foreign-source", &[&format!("{dir}/{name}")]);
            fs::remove_file(copy.root().join(&dir).join(name)).unwrap();
        }
    }
    copy.passes();
}

#[test]
fn data_files_and_build_output_are_fine() {
    let copy = Copy::new();
    for name in [
        "a.rs",
        "a.toml",
        "a.json",
        "a.md",
        "a.txt",
        "data.bin",
        "target/x.c",
    ] {
        copy.write(&format!("{}/src/{name}", copy.krate), "x\n");
    }
    copy.passes();
}

#[test]
fn only_the_program_and_the_tooling_are_inspected() {
    let copy = Copy::new();
    copy.write("scripts/tool.py", "print(1)\n");
    copy.write("tools/helper.c", "int x;\n");
    copy.passes();
    copy.write("crates/stray.c", "int x;\n"); // next to the crates, not in one
    copy.fails("foreign-source", &["crates/stray.c"]);
}

#[test]
fn build_script_using_native_build_crates() {
    let copy = Copy::new();
    copy.build_script("fn main() {\n    cc::Build::new().file(\"x.c\").compile(\"x\");\n}\n");
    copy.fails("build-script", &["build.rs:2", "`cc` crate"]);
    for (line, word) in [
        ("cmake::build(\"native\");", "`cmake` crate"),
        ("let b = bindgen::Builder::default();", "bindgen"),
        ("cxx_build::bridge(\"src/main.rs\");", "cxx-build"),
        ("pkg_config::probe_library(\"z\").unwrap();", "discovery"),
        (
            "println!(\"cargo:rustc-link-lib=z\");",
            "link native libraries",
        ),
        (
            "println!(\"cargo::rustc-link-search=native=/opt\");",
            "link native libraries",
        ),
    ] {
        copy.build_script(&format!("fn main() {{\n    {line}\n}}\n"));
        copy.fails("build-script", &[word]);
    }
}

#[test]
fn build_script_running_a_compiler_interpreter_or_shell() {
    let copy = Copy::new();
    for program in [
        "gcc",
        "clang++",
        "cl.exe",
        r"C:\\tools\\python3.12.exe",
        "/usr/bin/gcc-12",
        "cmake",
        "sh",
        "node",
    ] {
        copy.build_script(&format!(
            "fn main() {{\n    Command::new(\"{program}\").status();\n}}\n"
        ));
        copy.fails("build-script", &["build script runs `"]);
    }
    copy.build_script(
        "fn main() {\n    std::process::Command::new(std::env::var(\"CC\").unwrap());\n}\n",
    );
    copy.fails("build-script", &["not a string literal"]);
}

#[test]
fn harmless_build_scripts_and_comments_pass() {
    let copy = Copy::new();
    copy.build_script(
        "use std::process::Command;\nfn main() {\n    println!(\"cargo:rerun-if-changed=build.rs\");\n    \
         let _ = Command::new(\"git\").args([\"rev-parse\", \"HEAD\"]).output();\n}\n",
    );
    copy.passes();
    copy.build_script(
        "// we used to call cc::Build here, and cmake::build, and bindgen\n\
         /* Command::new(\"gcc\")\n   println!(\"cargo:rustc-link-lib=z\") */\nfn main() {}\n",
    );
    copy.passes();
}

#[test]
fn build_key_of_the_manifest_is_followed() {
    let copy = Copy::new();
    copy.replace(
        &copy.manifest(),
        "[package]\n",
        "[package]\nbuild = \"tools/build_main.rs\"\n",
    );
    copy.write(
        &format!("{}/tools/build_main.rs", copy.krate),
        "fn main() { cc::Build::new(); }\n",
    );
    copy.fails("build-script", &["tools/build_main.rs", "`cc` crate"]);
    copy.replace(
        &copy.manifest(),
        "build = \"tools/build_main.rs\"",
        "build = false",
    );
    copy.build_script("fn main() { cc::Build::new(); }\n");
    copy.passes();
}

#[test]
fn native_dependencies() {
    for (table, line, needle) in [
        (
            "build-dependencies",
            "cc = \"1\"",
            "[build-dependencies] depends on `cc`",
        ),
        ("dependencies", "libz-sys = \"1\"", "`libz-sys`"),
        (
            "dependencies",
            "harmless = { package = \"cc\", version = \"1\" }",
            "`cc`",
        ),
        (
            "target.'cfg(unix)'.dependencies",
            "libc-sys = \"1\"",
            "[target.cfg(unix).dependencies]",
        ),
        ("dev-dependencies", "cmake = \"1\"", "`cmake`"),
        ("dev-dependencies", "bindgen = \"1\"", "`bindgen`"),
        ("dev-dependencies", "cxx = \"1\"", "`cxx`"),
        ("dev-dependencies", "cxx-build = \"1\"", "`cxx-build`"),
        ("dev-dependencies", "pyo3 = \"1\"", "`pyo3`"),
        ("dev-dependencies", "pkg-config = \"1\"", "`pkg-config`"),
        ("dev-dependencies", "openssl_sys = \"1\"", "`openssl_sys`"),
    ] {
        let copy = Copy::new();
        copy.depend(&copy.manifest(), table, line);
        copy.fails("dependency", &[needle]);
    }
    let copy = Copy::new();
    copy.depend("Cargo.toml", "workspace.dependencies", "zstd-sys = \"2\"");
    copy.fails(
        "dependency",
        &["Cargo.toml: [workspace.dependencies] depends on `zstd-sys`"],
    );
    let copy = Copy::new();
    copy.depend("xtask/Cargo.toml", "dependencies", "ring-sys = \"1\"");
    copy.fails("dependency", &["xtask/Cargo.toml", "`ring-sys`"]);
}

#[test]
fn lock_file() {
    let copy = Copy::new();
    // Pure Rust despite its suffix, so only the banned names count here.
    copy.append(
        "Cargo.lock",
        "\n[[package]]\nname = \"windows-sys\"\nversion = \"0.0.1\"\n",
    );
    copy.passes();
    copy.append(
        "Cargo.lock",
        "\n[[package]]\nname = \"cc\"\nversion = \"1.2.3\"\n",
    );
    copy.fails("dependency", &["Cargo.lock: contains `cc`", "transitive"]);
}

#[test]
fn ordinary_dependencies_pass() {
    let copy = Copy::new();
    copy.depend(
        &copy.manifest(),
        "dependencies",
        "serde = \"1\"\nlibc = \"0.2\"\nsyn = \"2\"",
    );
    copy.passes();
}

#[test]
fn links_key() {
    let copy = Copy::new();
    copy.replace(
        &copy.manifest(),
        "[package]\n",
        "[package]\nlinks = \"z\"\n",
    );
    copy.fails("links", &["links = 'z'"]);
}

#[test]
fn foreign_abis() {
    for abi in ["C", "C-unwind", "system", "stdcall"] {
        let copy = Copy::new();
        let block = format!("{EXTERN} \"{abi}\"");
        copy.append(
            &copy.source(),
            &format!("\nunsafe {block} {{\n    fn abs(x: i32) -> i32;\n}}\n"),
        );
        copy.fails("extern", &[&block]);
    }
    let copy = Copy::new();
    copy.append(&copy.source(), &format!("\n{EXTERN} r\"C\" {{}}\n"));
    copy.fails("extern", &["non-Rust ABI"]);
    let copy = Copy::new();
    copy.append(
        &copy.source(),
        &format!("\npub {EXTERN} \"Rust\" fn ok() {{}}\n"),
    );
    copy.append(
        &copy.source(),
        &format!("\n// {EXTERN} \"C\" {{}}\n/* {EXTERN} \"C\" fn x() {{}} */\n"),
    );
    copy.passes();
    copy.append(
        &copy.source(),
        &format!("\n{LINK}\nunsafe {EXTERN} \"Rust\" {{}}\n"),
    );
    copy.fails("extern", &["attribute"]);
}

#[test]
fn foreign_abis_count_in_tests_and_tooling() {
    for rel in ["tests/ffi.rs", "examples/ffi.rs"].map(|f| format!("{}/{f}", Copy::new().krate)) {
        let copy = Copy::new();
        copy.write(&rel, &format!("{EXTERN} \"C\" fn cb() {{}}\n"));
        copy.fails("extern", &[&rel]);
    }
    let copy = Copy::new();
    copy.write(
        "xtask/src/ffi.rs",
        &format!("{EXTERN} \"C\" fn cb() {{}}\n"),
    );
    copy.fails("extern", &["xtask/src/ffi.rs"]);
}

#[test]
fn allow_entry_covers_exactly_its_finding() {
    let copy = Copy::new();
    let first = copy.c_file("a.c");
    copy.allow("foreign-source", &first, "needed");
    copy.passes();
    let second = copy.c_file("b.c");
    let found = copy.fails("foreign-source", &[&second]);
    assert_eq!(found.len(), 1);
}

#[test]
fn allow_entry_with_a_wildcard() {
    let copy = Copy::new();
    copy.c_file("a.c");
    copy.c_file("b.c");
    copy.allow("foreign-source", "crates/*/src/*.c", "needed");
    copy.passes();
}

#[test]
fn allow_entry_is_bound_to_its_rule() {
    let copy = Copy::new();
    let file = copy.c_file("a.c");
    copy.allow("extern", &file, "needed");
    copy.fails("allowlist", &["matches nothing"]);
    copy.fails("foreign-source", &[&file]);
}

#[test]
fn dependency_entry_covers_manifest_and_lock() {
    let copy = Copy::new();
    copy.append(
        "Cargo.lock",
        "\n[[package]]\nname = \"cc\"\nversion = \"1.2.3\"\n",
    );
    copy.depend(&copy.manifest(), "dependencies", "cc = \"1\"");
    assert_eq!(copy.fails("dependency", &["`cc`"]).len(), 2);
    copy.allow("dependency", "cc", "needed");
    copy.passes();
}

#[test]
fn broken_allow_entries_are_errors_and_allow_nothing() {
    let copy = Copy::new();
    let file = copy.c_file("a.c");
    let entry = format!("[[allow]]\nrule = \"foreign-source\"\nmatch = \"{file}\"\n");
    copy.write(ALLOW_FILE, &entry);
    copy.fails("allowlist", &["reason", "approved_by"]);
    copy.fails("foreign-source", &[&file]);
    copy.write(ALLOW_FILE, "");
    copy.allow("foreign-source", &file, "   ");
    copy.fails("allowlist", &["needs non-empty reason"]);
    copy.write(ALLOW_FILE, "");
    copy.allow("everything", "*", "needed");
    copy.fails("allowlist", &["cannot be allowed"]);
    copy.write(ALLOW_FILE, "allow = true\n");
    copy.fails("allowlist", &["use [[allow]] tables"]);
    copy.write(ALLOW_FILE, "[[allow\n");
    copy.fails("layout", &["cannot read"]);
}

#[test]
fn unused_allow_entry_is_an_error() {
    let copy = Copy::new();
    copy.allow("dependency", "libz-sys", "needed");
    copy.fails("allowlist", &["matches nothing", "libz-sys"]);
}

#[test]
fn without_an_allow_file_nothing_is_allowed() {
    let copy = Copy::new();
    fs::remove_file(copy.root().join(ALLOW_FILE)).unwrap();
    copy.passes();
    let file = copy.c_file("a.c");
    copy.fails("foreign-source", &[&file]);
}
