// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! The license of this checkout, and proof that the checker reports each kind of regression.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::fs;

use common::{append, copy_checkout, crates, flat, re, read, read_at, replace, root, write, xtask};
use tempfile::TempDir;
use xtask::license::{KEY_CLAUSES, TITLE, problems};

// The holder may be adjusted in a program made from the template, so any non-empty holder is accepted here.
const COPYRIGHT_LINE: &str = r"(?m)^Copyright \(c\) \d{4} \S.*$";

const MIT: &str = "MIT License\n\nCopyright 2026 Someone\n\nPermission is hereby granted, free of charge, to any \
                   person obtaining a copy\nof this software.\n";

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
fn license_is_proprietary_and_holds_no_mail_address() {
    let text = read("LICENSE");
    assert!(text.starts_with(TITLE));
    assert!(!text.contains("MIT License") && !text.contains("Permission is hereby granted"));
    assert!(re(COPYRIGHT_LINE).is_match(&text));
    assert!(!text.contains('@'));
}

#[test]
fn cargo_uses_the_license_file() {
    let workspace = read("Cargo.toml");
    assert!(
        workspace.contains("license-file = \"LICENSE\"") && workspace.contains("publish = false")
    );
    assert!(!workspace.contains("license = \"MIT\""));
    let crates = crates(&root());
    assert_ne!(crates, [""; 0]);
    for dir in crates.iter().map(String::as_str).chain(["xtask"]) {
        assert!(
            read(&format!("{dir}/Cargo.toml")).contains("license-file.workspace = true"),
            "{dir}"
        );
    }
}

#[test]
fn mit_text_is_reported() {
    let dir = copy();
    write(dir.path(), "LICENSE", MIT);
    reported(&dir, "MIT License");
    reported(&dir, "Permission is hereby granted");
    reported(&dir, "title");
}

#[test]
fn mit_text_appended_to_the_license_is_reported() {
    let dir = copy();
    append(dir.path(), "LICENSE", &format!("\n{MIT}"));
    reported(&dir, "LICENSE contains MIT text");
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
fn spdx_license_in_the_workspace_is_reported() {
    let dir = copy();
    replace(
        dir.path(),
        "Cargo.toml",
        "license-file = \"LICENSE\"",
        "license = \"MIT\"",
    );
    reported(&dir, "license = \"MIT\"");
    reported(&dir, "needs license-file");
    replace(
        dir.path(),
        "Cargo.toml",
        "license = \"MIT\"",
        "license = \"Apache-2.0\"",
    );
    reported(&dir, "SPDX `license = ...` is not allowed");
}

#[test]
fn removed_license_file_is_reported() {
    let dir = copy();
    replace(dir.path(), "Cargo.toml", "license-file = \"LICENSE\"\n", "");
    reported(&dir, "needs license-file");
}

#[test]
fn every_crate_and_the_tooling_must_inherit_the_license_file() {
    for member in crates(&root()).iter().map(String::as_str).chain(["xtask"]) {
        let dir = copy();
        let manifest = format!("{member}/Cargo.toml");
        replace(
            dir.path(),
            &manifest,
            "license-file.workspace = true",
            "license.workspace = true",
        );
        reported(
            &dir,
            &format!("{manifest}: needs license-file.workspace = true"),
        );
    }
}

#[test]
fn each_key_clause_is_required() {
    let dir = copy();
    let good = flat(&read("LICENSE"));
    for (what, phrase) in KEY_CLAUSES {
        let without = re(&format!("(?i){}", regex::escape(phrase)))
            .replace_all(&good, "")
            .into_owned();
        write(dir.path(), "LICENSE", &without);
        reported(&dir, &format!("missing the {what} clause"));
    }
}

#[test]
fn another_copyright_holder_still_passes() {
    let dir = copy();
    let other =
        "Copyright 2027 Contoh Holder Lain. All rights reserved.".replace("2027", "(c) 2027");
    let text = read_at(dir.path(), "LICENSE");
    let text = re(COPYRIGHT_LINE)
        .replacen(&text, 1, regex::NoExpand(&other))
        .into_owned();
    assert!(text.contains(&other));
    write(dir.path(), "LICENSE", &text);
    assert_eq!(problems(dir.path()), [""; 0]);
}

#[test]
fn title_is_required() {
    let dir = copy();
    replace(dir.path(), "LICENSE", TITLE, "Some Other License");
    reported(&dir, "title");
}
