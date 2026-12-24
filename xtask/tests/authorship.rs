// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! The visible authorship of Ferrule: `NOTICE`, Cargo authors, source headers and the README credit.
//!
//! Year and holder are read from `LICENSE`, not repeated here. Removed from generated programs, which keep `NOTICE`
//! and the header lines of the files they inherit.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::fs;

use common::{files, flat, re, read, root};
use regex::Regex;
use toml::Table;
use xtask::generate::TEMPLATE_ONLY;
use xtask::util::{crate_directories, relative};

const BRAND: &str = "DummVinci";
const PROFILE: &str = "https://github.com/dummJo";
/// In two parts: a source file may contain the phrase only in its header.
const COPYRIGHT: &str = concat!("Copyright", " (c)");

fn email() -> Regex {
    re(r"[\w.+-]+@[\w-]+\.[\w.-]+")
}

fn license_year_and_holder() -> (String, String) {
    let line = re(r"(?m)^Copyright \(c\) (\d{4}) (\S+)\. All rights reserved\.$");
    let license = read("LICENSE");
    let found = line.captures(&license).unwrap();
    (found[1].to_owned(), found[2].to_owned())
}

#[test]
fn notice_credits_the_holder_and_grants_nothing() {
    let (year, holder) = license_year_and_holder();
    let text = read("NOTICE");
    assert!(text.starts_with("Ferrule by DummVinci\n"));
    assert!(text.contains(&format!(
        "\n{COPYRIGHT} {year} {holder}. All rights reserved.\n"
    )));
    for needle in [
        &format!("{holder} / {BRAND}"),
        PROFILE,
        "LICENSE",
        "grants no permission",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
    assert!(
        !email().is_match(&text),
        "NOTICE must hold public names only"
    );
}

#[test]
fn there_is_one_notice_and_packages_carry_it() {
    let paths = files(&root()).into_iter().map(|p| relative(&root(), &p));
    let notices: Vec<_> = paths
        .filter(|p| {
            p.rsplit('/')
                .next()
                .unwrap()
                .to_uppercase()
                .starts_with("NOTICE")
        })
        .collect();
    assert_eq!(notices, ["NOTICE"]);
    let manifest: Table = read("dist/release-manifest.toml").parse().unwrap();
    assert!(
        manifest["allow"]["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str() == Some("NOTICE"))
    );
}

#[test]
fn cargo_authors_are_the_public_name_only() {
    let workspace: Table = read("Cargo.toml").parse().unwrap();
    let authors = workspace["workspace"]["package"]["authors"]
        .as_array()
        .unwrap();
    assert_eq!(authors.len(), 1);
    assert_eq!(authors[0].as_str().unwrap(), license_year_and_holder().1);
    let crates = crate_directories(&root());
    assert!(crates.len() >= 3);
    for dir in crates {
        let manifest: Table = fs::read_to_string(dir.join("Cargo.toml"))
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            manifest["package"]["authors"]["workspace"].as_bool(),
            Some(true),
            "{}",
            dir.display()
        );
    }
}

#[test]
fn every_source_starts_with_the_header() {
    let (year, holder) = license_year_and_holder();
    let header = format!(
        "// {COPYRIGHT} {year} {holder} / {BRAND}. All rights reserved. See LICENSE and NOTICE.\n"
    );
    let sources: Vec<_> = files(&root())
        .into_iter()
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    assert!(sources.len() >= 3);
    for path in sources {
        let (rel, text) = (relative(&root(), &path), fs::read_to_string(&path).unwrap());
        assert!(text.starts_with(&header), "{rel}");
        assert_eq!(
            text.matches(COPYRIGHT).count(),
            1,
            "{rel}: header repeated or extra"
        );
        assert!(!email().is_match(&text), "{rel}: contact data");
    }
}

#[test]
fn readme_credits_the_author() {
    let (year, holder) = license_year_and_holder();
    let text = read("README.md");
    let (credit, line) = (
        format!("{holder} / {BRAND}"),
        format!("{COPYRIGHT} {year} {holder}"),
    );
    for needle in [credit.as_str(), PROFILE, &line, "](LICENSE)", "](NOTICE)"] {
        assert!(text.contains(needle), "{needle}");
    }
}

#[test]
fn generator_keeps_provenance_and_drops_this_test() {
    assert!(TEMPLATE_ONLY.contains(&"xtask/tests/authorship.rs"));
    assert!(
        !TEMPLATE_ONLY
            .iter()
            .any(|p| p.contains("NOTICE") || p.contains("LICENSE"))
    );
}

#[test]
fn authenticity_guide_claims_no_signature() {
    let (text, flat) = (
        read("docs/AUTHENTICITY.md"),
        flat(&read("docs/AUTHENTICITY.md")),
    );
    assert!(
        flat.to_lowercase()
            .contains("signed releases are not active")
    );
    for needle in [
        "no revision and no package can be authenticated by signature",
        "proves only that its files match that list",
        "only when the checksum manifest is itself authenticated",
    ] {
        assert!(flat.contains(needle), "{needle}");
    }
    for needle in [
        "## Layer 1: origin",
        "## Layer 2: package integrity",
        "## Binding a package to the publisher",
        "git -c gpg.ssh.allowedSignersFile=allowed_signers verify-tag",
        "sha256sum -c SHA256SUMS",
        "Get-FileHash",
        "ssh-keygen -Y verify",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
    assert!(!re("ssh-(?:ed25519|rsa) AAAA[0-9A-Za-z+/]{20,}").is_match(&text));
    assert!(!text.contains(concat!("PRIVATE", " KEY")) && !email().is_match(&text));
}
