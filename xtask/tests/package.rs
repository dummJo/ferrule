// Copyright (c) 2026 dummJo / DummVinci. MIT licensed, see LICENSE and NOTICE.
//! The packaging boundary, and a real release after extraction.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{read, root, stderr, stdout};
use serde_json::{Value, json};
use tempfile::TempDir;
use xtask::package::{
    Machine, Plan, Policy, assemble, checked_payload, scan_file, stage_files, write_package,
};
use xtask::util::{canonical, sha256, walk};

fn policy() -> Policy {
    Policy::parse(&read("dist/release-manifest.toml")).unwrap()
}

/// A made-up build machine, so the tests do not depend on this one.
fn machine() -> Machine {
    let entries = [
        ("home", r"C:\Users\ubuntu"),
        ("username", "ubuntu"),
        ("workspace", r"D:\work\tree"),
        ("cargo_home", r"C:\Users\ubuntu\.cargo"),
        ("sysroot", r"C:\Users\ubuntu\.rustup\toolchains\stable"),
    ];
    Machine(entries.map(|(k, v)| (k, v.to_owned())).into())
}

/// A workspace that only consists of what gets packaged.
struct Tree {
    _dir: TempDir,
    root: PathBuf,
    out: PathBuf,
    plan: Plan,
    policy: Policy,
}

impl Tree {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let root = canonical(dir.path()).unwrap();
        let policy = policy();
        for name in &policy.files {
            let dest = root.join(name);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::copy(common::root().join(name), dest).unwrap();
        }
        fs::create_dir_all(root.join("crates/demo-cli")).unwrap();
        fs::create_dir_all(root.join("target/release")).unwrap();
        fs::write(root.join("crates/demo-cli/Cargo.toml"), "").unwrap();
        fs::write(root.join("target/release/demo"), b"\x00\xff\x01").unwrap();
        let plan = Plan::from_metadata(&root, &metadata(&root, &["crates/demo-cli"]), "test-host")
            .unwrap();
        Self {
            out: root.join("out"),
            _dir: dir,
            root,
            plan,
            policy,
        }
    }

    fn assemble(&self) -> anyhow::Result<()> {
        assemble(&self.plan, &machine(), &self.policy, &self.out)
    }

    #[track_caller]
    fn refused(&self, result: anyhow::Result<()>, reason: &str) {
        let error = format!("{:#}", result.unwrap_err());
        assert!(error.contains(reason), "{reason:?} not in {error:?}");
        assert!(!self.out.exists(), "something was written");
    }

    fn output(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        walk(&self.out, &[])
            .unwrap()
            .into_iter()
            .map(|p| (p.clone(), fs::read(p).unwrap()))
            .collect()
    }
}

fn metadata(root: &Path, packages: &[&str]) -> String {
    let package = |dir: &&str| {
        json!({
            "name": dir.rsplit('/').next(), "version": "2.0.1", "manifest_path": root.join(dir).join("Cargo.toml"),
            "targets": [{ "kind": ["bin"], "name": "demo" }, { "kind": ["test"], "name": "cli" }],
        })
    };
    let packages: Vec<_> = packages.iter().map(package).collect();
    json!({ "workspace_root": root, "target_directory": root.join("target"), "packages": packages })
        .to_string()
}

fn scan(data: &[u8], binary: bool) -> Result<(), String> {
    scan_file("file", data, binary, &machine(), &policy()).map_err(|e| format!("{e:#}"))
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn package_is_repeatable_and_ignores_build_side_files() {
    let tree = Tree::new();
    fs::write(tree.root.join("target/release/demo.pdb"), "debug data").unwrap();
    tree.assemble().unwrap();
    let first = tree.output();
    let zip =
        zip::ZipArchive::new(fs::File::open(tree.out.join(&tree.plan.archive)).unwrap()).unwrap();
    let names: BTreeSet<_> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    let expected = tree.policy.files.iter().cloned().chain(["demo".to_owned()]);
    assert_eq!(names, expected.collect());
    tree.assemble().unwrap();
    assert_eq!(first, tree.output());
    fs::write(tree.out.join("mine.txt"), "keep").unwrap();
    assert!(
        tree.assemble()
            .unwrap_err()
            .to_string()
            .contains("unexpected entry")
    );
    assert_eq!(
        fs::read_to_string(tree.out.join("mine.txt")).unwrap(),
        "keep"
    );
}

#[test]
fn only_the_program_is_packaged() {
    let tree = Tree::new();
    fs::create_dir_all(tree.root.join("xtask")).unwrap();
    fs::create_dir_all(tree.root.join("crates/other")).unwrap();
    for dir in ["xtask", "crates/other"] {
        fs::write(tree.root.join(dir).join("Cargo.toml"), "").unwrap();
    }
    let plan = |packages: &[&str]| {
        Plan::from_metadata(
            &tree.root,
            &metadata(&tree.root, packages),
            "x86_64-pc-windows-msvc",
        )
    };
    let found = plan(&["crates/demo-cli", "xtask"]).unwrap();
    assert_eq!(
        (found.package.as_str(), found.binaries.len()),
        ("demo-cli", 1)
    );
    assert_eq!(found.archive, "demo-cli-2.0.1-x86_64-pc-windows-msvc.zip");
    assert!(found.binaries["demo.exe"].ends_with("target/release/demo.exe"));
    for (packages, count) in [
        (&["xtask"][..], 0),
        (&["crates/demo-cli", "crates/other"], 2),
    ] {
        let error = plan(packages).unwrap_err().to_string();
        assert!(error.contains(&format!("found {count}")), "{error}");
    }
    let elsewhere = canonical(&std::env::temp_dir()).unwrap();
    assert!(
        Plan::from_metadata(&elsewhere, &metadata(&tree.root, &["crates/demo-cli"]), "x").is_err()
    );
}

#[test]
fn staged_files_that_were_not_scanned_are_refused() {
    let tree = Tree::new();
    for (stray, data, reason) in [
        ("extra.pdb", "unlisted", "denied"),
        (".env", "unlisted", "denied"),
        ("notes.txt", "unlisted", "outside the allowlist"),
        ("demo", "changed", "changed after scanning"),
        ("empty/x.txt", "unlisted", "unexpected staging entry"),
    ] {
        let stage = TempDir::new().unwrap();
        let digests = stage_files(stage.path(), &tree.plan, &machine(), &tree.policy).unwrap();
        assert!(checked_payload(stage.path(), &tree.policy, &digests).is_ok());
        common::write(stage.path(), stray, data);
        let result = checked_payload(stage.path(), &tree.policy, &digests)
            .and_then(|payload| write_package(&tree.out, &tree.plan, &payload));
        tree.refused(result, reason);
    }
    let stage = TempDir::new().unwrap();
    let digests = stage_files(stage.path(), &tree.plan, &machine(), &tree.policy).unwrap();
    fs::remove_file(stage.path().join("LICENSE")).unwrap();
    let error = checked_payload(stage.path(), &tree.policy, &digests)
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing package path"), "{error}");
}

#[test]
fn names_in_the_policy_are_checked() {
    for name in [
        "extra.PDB",
        ".env.local",
        "a.dSYM/Contents/info",
        "fixtures/private-1/log",
        "docs/.git/config",
    ] {
        let mut tree = Tree::new();
        tree.policy.files.insert(0, name.into());
        tree.refused(tree.assemble(), "denied package path");
    }
    for name in [
        "../other",
        "/other",
        "a//b",
        "C:other",
        "docs\\other",
        "readme.md",
        "a.",
        "",
    ] {
        let mut tree = Tree::new();
        tree.policy.files.insert(0, name.into());
        tree.refused(tree.assemble(), "package path");
    }
    let mut tree = Tree::new();
    tree.policy.files.push("docs/MISSING.md".into());
    tree.refused(tree.assemble(), "docs/MISSING.md: cannot read");
}

#[test]
fn incomplete_policies_are_refused() {
    let text = read("dist/release-manifest.toml");
    for key in ["files", "patterns", "machine", "binaries"] {
        let broken = text.replace(&format!("{key} = "), &format!("{key}_old = "));
        assert_ne!(broken, text, "{key}");
        assert!(
            Policy::parse(&broken)
                .unwrap_err()
                .to_string()
                .contains("incomplete release policy"),
            "{key}"
        );
    }
    assert!(Policy::parse("").is_err() && Policy::parse("[").is_err());
    let unknown = text.replace("\"username\"", "\"user name\"");
    assert_ne!(unknown, text);
    assert!(
        Policy::parse(&unknown)
            .unwrap_err()
            .to_string()
            .contains("unknown scan.machine key")
    );
}

#[test]
fn blocked_content_at_the_end_of_a_long_document() {
    for (text, reason) in [
        (
            "-----BEGIN RSA PRIVATE KEY-----\nfake\n-----END RSA PRIVATE KEY-----",
            "blocked content pattern",
        ),
        (concat!("gh", "p_fixture"), "blocked content pattern"),
        (concat!("github", "_pat_fixture"), "blocked content pattern"),
        (
            concat!("AK", "IAA0A0A0A0A0A0A0A0"),
            "blocked content pattern",
        ),
        ("Password \t= example", "blocked content pattern"),
        ("see C:/users/UBUNTU/x", "local home"),
        ("login: ubuntu", "local username"),
    ] {
        let tree = Tree::new();
        let long = format!("{}\n{text}", "x".repeat(131_072));
        fs::write(tree.root.join("docs/PROTECTION.md"), long).unwrap();
        tree.refused(tree.assemble(), reason);
    }
    assert!(
        scan(b"a\0b", false)
            .unwrap_err()
            .contains("expected UTF-8 text")
    );
    assert!(
        scan(b"a\xffb", false)
            .unwrap_err()
            .contains("expected UTF-8 text")
    );
}

#[test]
fn account_name_in_documents() {
    for text in [
        "ubuntu",
        "by ubuntu",
        "Owner\t ubuntu.",
        "ubuntu@host",
        "see ubuntu/x",
        "a: ubuntu",
        "'ubuntu'",
        "~ubuntu",
        "`Ubuntu`",
        "x\n  ubuntu runs it",
    ] {
        assert!(scan(text.as_bytes(), false).is_err(), "{text:?} passed");
    }
    for text in [
        "runs on ubuntu",
        "ubuntus",
        "xubuntu",
        "standby ubuntu",
        "works on Ubuntu 24.04",
        "a-ubuntu",
    ] {
        assert_eq!(scan(text.as_bytes(), false), Ok(()), "{text:?}");
    }
    // Linear time: this took minutes with a backtracking pattern.
    assert!(scan(" ".repeat(2_000_000).as_bytes(), false).is_ok());
}

#[test]
fn wide_strings_in_binaries() {
    let token = utf16(concat!("gh", "p_fixture"));
    for prefix in [&b"\xff"[..], b"\xff\xff"] {
        assert!(
            scan(&[prefix, &token].concat(), true)
                .unwrap_err()
                .contains("blocked content pattern")
        );
    }
}

#[test]
fn machine_paths_in_binaries() {
    for path in [r"C:\Users\ubuntu\src", "c:/users/UBUNTU/src"] {
        for data in [path.as_bytes().to_vec(), utf16(path)] {
            let error = scan(&[b"\0\xff", &data[..], b"\0"].concat(), true).unwrap_err();
            assert!(error.contains("local home"), "{error}");
        }
    }
}

#[test]
fn compiler_identification_is_not_an_account_name() {
    for ident in [
        "GCC: (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0",
        "GCC: (Ubuntu 13.2.0-23ubuntu4) 13.2.0",
        "Ubuntu clang version 14.0.0-1ubuntu1.1",
        "Linker: Ubuntu LLD 14.0.0",
    ] {
        let data = [
            b"\x7fELF\0",
            ident.as_bytes(),
            b"\0",
            ident.as_bytes(),
            b"\0.text\0",
        ]
        .concat();
        assert_eq!(scan(&data, true), Ok(()), "{ident}");
    }
}

#[test]
fn account_name_elsewhere_in_a_binary_is_refused() {
    let ident = "GCC: (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0";
    for text in [
        "ubuntu",                 // a string of its own
        "ubuntuassertion failed", // glued to the next string
        "user=ubuntu",
        "/srv/ubuntu/x.rs",
        "GCC: (GNU) 11.4.0 /srv/ubuntu/x.c", // a path after the version
        "GCC: (/srv/ubuntu/gcc) 11.4.0",
        "GCC: (Ubuntu 11.4.0) built by ubuntu@host",
        "GCC: (Ubuntu 11.4.0", // not a complete identification
    ] {
        for data in [text.as_bytes().to_vec(), utf16(text)] {
            let data = [ident.as_bytes(), b"\0", &data[..], b"\0"].concat();
            assert!(
                scan(&data, true).unwrap_err().contains("local username"),
                "{text:?} passed"
            );
        }
    }
    let unterminated = scan(ident.as_bytes(), true);
    assert!(unterminated.unwrap_err().contains("local username"));
}

#[test]
fn flags_keep_existing_options_and_spaces() {
    let mut machine = machine();
    machine.0.insert("workspace", r"D:\with spaces".into());
    let split = |flags: String| flags.split('\x1f').map(str::to_owned).collect::<Vec<_>>();
    let flags = split(machine.rustflags(None, Some("-D warnings")));
    assert_eq!(flags[..2], ["-D", "warnings"]);
    for map in [
        r"D:\with spaces=/workspace",
        "D:/with spaces=/workspace",
        r"C:\Users\ubuntu\.cargo=/cargo",
    ] {
        assert!(
            flags.contains(&format!("--remap-path-prefix={map}")),
            "{map} not in {flags:?}"
        );
    }
    // Sources that build scripts generate are in the target directory, wherever that is.
    let mut outside = machine.clone();
    outside.0.insert("target", r"C:\Users\ubuntu\out".into());
    let flags = split(outside.rustflags(None, None));
    assert!(flags.contains(&r"--remap-path-prefix=C:\Users\ubuntu\out=/target".to_owned()));
    // rustc uses the last match, so a nested path must come after its parent.
    machine
        .0
        .insert("workspace", r"C:\Users\ubuntu\.cargo\checkout".into());
    let flags = split(machine.rustflags(Some("--cfg\x1fa b"), Some("ignored")));
    assert_eq!(flags[..2], ["--cfg", "a b"]);
    let at = |to: &str| flags.iter().position(|f| f.ends_with(to)).unwrap();
    assert!(at("=/cargo") < at("=/workspace"));
}

/// Slow: compile in an empty target directory, verify the ZIP and run the extracted program.
#[test]
fn extracted_release_runs() {
    let dir = TempDir::new().unwrap();
    let base = canonical(dir.path()).unwrap();
    let (out, extracted) = (base.join("out"), base.join("extracted"));
    let run = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["package", "--root"])
        .arg(root())
        .arg("--out")
        .arg(&out)
        .current_dir(&base)
        .env("CARGO_TARGET_DIR", base.join("target"))
        .output()
        .unwrap();
    assert!(run.status.success(), "{}{}", stdout(&run), stderr(&run));

    let index: Vec<Value> =
        serde_json::from_slice(&fs::read(out.join("contents.json")).unwrap()).unwrap();
    let entries = fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap());
    let archive = entries
        .into_iter()
        .find(|n| Path::new(n).extension().is_some_and(|x| x == "zip"))
        .unwrap();
    assert_eq!(fs::read_dir(&out).unwrap().count(), 3);
    let sums = [&archive, "contents.json"]
        .map(|n| format!("{}  {n}\n", sha256(&fs::read(out.join(n)).unwrap())));
    assert_eq!(
        fs::read_to_string(out.join("SHA256SUMS")).unwrap(),
        sums.concat()
    );

    let policy = policy();
    let documents = [
        "LICENSE",
        "NOTICE",
        "README.md",
        "SECURITY.md",
        "docs/PROTECTION.md",
    ];
    assert_eq!(
        policy
            .files
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        documents.into()
    );
    let mut zip = zip::ZipArchive::new(fs::File::open(out.join(&archive)).unwrap()).unwrap();
    assert_eq!(zip.len(), index.len());
    let mut program = None;
    for (i, row) in index.iter().enumerate() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let document = documents.contains(&name.as_str());
        assert_eq!(
            entry.last_modified(),
            Some(zip::DateTime::default()),
            "{name}"
        );
        assert_eq!(
            entry.unix_mode().unwrap() & 0o777,
            if document { 0o644 } else { 0o755 },
            "{name}"
        );
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut data).unwrap();
        assert_eq!(
            *row,
            json!({ "path": name, "size": data.len(), "sha256": sha256(&data) })
        );
        let original = if document {
            root()
        } else {
            base.join("target/release")
        };
        assert_eq!(data, fs::read(original.join(&name)).unwrap(), "{name}");
        if !document {
            assert!(program.replace(name).is_none(), "more than one program");
        }
    }
    zip.extract(&extracted).unwrap(); // also restores the Unix modes
    let program = extracted.join(program.unwrap());
    let run = |arg: &str| {
        Command::new(&program)
            .arg(arg)
            .current_dir(&extracted)
            .output()
            .unwrap()
    };
    let help = run("--help");
    assert!(help.status.success() && stdout(&help).to_lowercase().contains("usage:"));
    if stdout(&help).contains("--version") {
        let version = run("--version");
        assert!(version.status.success());
        assert!(archive.contains(stdout(&version).split_whitespace().last().unwrap()));
    }
    let wrong = run("--not-an-option");
    assert!(!wrong.status.success() && stderr(&wrong).to_lowercase().contains("usage:"));
    // template-only:start
    assert_eq!(stdout(&run("Jo")).trim(), "Hello, Jo!");
    // template-only:end
}
