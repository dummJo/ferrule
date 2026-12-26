// Copyright (c) 2026 dummJo / DummVinci. MIT licensed, see LICENSE and NOTICE.
//! The license of this checkout, and proof that the checker reports each kind of regression.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::fs;

use common::{append, copy_checkout, crates, flat, read, read_at, replace, root, write, xtask};
use tempfile::TempDir;
use xtask::license::{COPYRIGHT_LINE, TERMS, TITLE, problems};

fn copy() -> TempDir {
    let dir = TempDir::new().unwrap();
    let mut parts = vec![
        "LICENSE".to_owned(),
        "Cargo.toml".into(),
        "xtask/Cargo.toml".into(),
    ];
    parts.extend(crates(&root()).iter().map(|c| format!("{c}/Cargo.toml")));
    copy_checkout(
        dir.path(),
        &parts.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    assert_eq!(problems(dir.path()), [""; 0]);
    dir
}

fn reported(dir: &TempDir, fragment: &str) {
    let found = problems(dir.path());
    assert!(
        found.iter().any(|f| f.contains(fragment)),
        "{fragment:?} not in {found:?}"
    );
}

#[test]
fn this_checkout_has_no_violations() {
    assert_eq!(problems(&root()), [""; 0]);
    let out = xtask(&["license"]);
    assert_eq!(
        (out.status.code(), common::stdout(&out).trim()),
        (Some(0), "license policy: OK")
    );
}

#[test]
fn license_is_mit_with_the_authors_line_and_no_mail_address() {
    let text = read("LICENSE");
    assert!(text.starts_with(&format!("{TITLE}\n\n{COPYRIGHT_LINE}\n")));
    assert_eq!(
        COPYRIGHT_LINE,
        ["Copyright", "(c)", "2026", "dummJo"].join(" ")
    );
    assert!(!text.contains('@'));
}

#[test]
fn cargo_names_the_license() {
    let workspace = read("Cargo.toml");
    assert!(workspace.contains("license = \"MIT\"") && workspace.contains("publish = false"));
    let crates = crates(&root());
    assert_ne!(crates, [""; 0]);
    for dir in crates.iter().map(String::as_str).chain(["xtask"]) {
        assert!(
            read(&format!("{dir}/Cargo.toml")).contains("license.workspace = true"),
            "{dir}"
        );
    }
}

#[test]
fn the_authors_line_cannot_be_removed_or_changed() {
    let other = COPYRIGHT_LINE.replace("dummJo", "Contoh Holder Lain");
    for changed in [
        "",
        &other,
        &COPYRIGHT_LINE.replace("2026", "2027"),
        &format!("{COPYRIGHT_LINE} and others"),
    ] {
        let dir = copy();
        replace(dir.path(), "LICENSE", COPYRIGHT_LINE, changed);
        reported(&dir, &format!("missing the line '{COPYRIGHT_LINE}'"));
    }
}

#[test]
fn another_copyright_line_may_be_added() {
    let other = COPYRIGHT_LINE.replace("2026 dummJo", "2027 Contoh Holder Lain");
    for both in [
        format!("{COPYRIGHT_LINE}\n{other}"),
        format!("{other}\n{COPYRIGHT_LINE}"),
    ] {
        let dir = copy();
        replace(dir.path(), "LICENSE", COPYRIGHT_LINE, &both);
        assert_eq!(problems(dir.path()), [""; 0]);
    }
}

#[test]
fn each_paragraph_is_required() {
    let good = flat(&read("LICENSE"));
    for paragraph in TERMS {
        let dir = copy();
        assert!(good.contains(paragraph));
        let without = good.replace(paragraph, "").replacen(
            &format!("{TITLE} {COPYRIGHT_LINE}"),
            &format!("{TITLE}\n{COPYRIGHT_LINE}\n"),
            1,
        );
        write(dir.path(), "LICENSE", &without);
        assert_eq!(
            problems(dir.path()),
            ["LICENSE does not hold the unchanged MIT text"]
        );
    }
}

#[test]
fn changed_or_added_terms_are_reported() {
    let dir = copy();
    replace(dir.path(), "LICENSE", "free of charge", "for a fee");
    reported(&dir, "unchanged MIT text");
    let dir = copy();
    append(dir.path(), "LICENSE", "\nCommercial use is not allowed.\n");
    reported(&dir, "unchanged MIT text");
}

#[test]
fn windows_line_endings_are_accepted() {
    let dir = copy();
    let text = read_at(dir.path(), "LICENSE").replace('\n', "\r\n");
    write(dir.path(), "LICENSE", &text);
    assert_eq!(problems(dir.path()), [""; 0]);
}

#[test]
fn missing_files_are_reported() {
    let dir = copy();
    fs::remove_file(dir.path().join("LICENSE")).unwrap();
    fs::remove_file(dir.path().join("Cargo.toml")).unwrap();
    reported(&dir, "LICENSE is missing");
    reported(&dir, "Cargo.toml is missing");
}

#[test]
fn another_license_in_the_workspace_is_reported() {
    for other in ["license = \"Apache-2.0\"", "license-file = \"LICENSE\"", ""] {
        let dir = copy();
        replace(dir.path(), "Cargo.toml", "license = \"MIT\"", other);
        reported(&dir, "needs license = \"MIT\"");
    }
}

#[test]
fn every_crate_and_the_tooling_must_inherit_the_license() {
    for member in crates(&root()).iter().map(String::as_str).chain(["xtask"]) {
        let dir = copy();
        let manifest = format!("{member}/Cargo.toml");
        replace(
            dir.path(),
            &manifest,
            "license.workspace = true",
            "license-file = \"../LICENSE\"",
        );
        reported(&dir, &format!("{manifest}: needs license.workspace = true"));
        reported(&dir, &format!("{manifest}: license-file is not allowed"));
    }
}

#[test]
fn title_is_required() {
    let dir = copy();
    replace(dir.path(), "LICENSE", TITLE, "Some Other License");
    reported(&dir, "title");
}
