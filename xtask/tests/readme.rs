// Copyright (c) 2026 dummJo / DummVinci. MIT licensed, see LICENSE and NOTICE.
//! `README.md` and `docs/BRANDING.md`: links resolve, claims stay inside what the repository proves.
//!
//! Removed from generated programs, whose README is generated.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::collections::BTreeSet;

use common::{files, flat, re, read, root};
use xtask::util::relative;

/// Wording that would claim more than the repository proves (see `docs/BRANDING.md`).
const BANNED: [&str; 18] = [
    "production[- ]ready",
    "unhackable",
    "tamper[- ]proof",
    "blazing",
    "seamless",
    r"\brobust\b",
    r"\bpowerful\b",
    "battle[- ]tested",
    "enterprise",
    "rust[- ]only",
    "100% rust",
    "pure rust",
    "free to use",
    r"\bsecure[ds]?\b",
    r"\bhardened\b",
    r"\bobfuscat",
    "anti[- ]reverse",
    "contributions welcome",
];

fn readme() -> String {
    read("README.md")
}

fn without_code_blocks(text: &str) -> String {
    re("(?s)```.*?```").replace_all(text, "").into_owned()
}

/// Text below a second-level heading, up to the next one.
fn section(title: &str) -> String {
    let text = readme();
    let start = text
        .find(&format!("\n## {title}\n"))
        .unwrap_or_else(|| panic!("no section {title}"));
    let body = &text[start + title.len() + 5..];
    body[..body.find("\n## ").unwrap_or(body.len())].to_owned()
}

/// GitHub's anchor for a heading: lowercase, no punctuation, hyphens for spaces.
fn slug(heading: &str) -> String {
    re(r"[^\w\- ]")
        .replace_all(&heading.trim().to_lowercase(), "")
        .replace(' ', "-")
}

fn all(pattern: &str, text: &str) -> Vec<String> {
    re(pattern)
        .captures_iter(text)
        .map(|c| c[c.len() - 1].to_owned())
        .collect()
}

#[test]
fn single_h1_is_the_display_name() {
    assert_eq!(
        all("(?m)^# (.+)$", &without_code_blocks(&readme())),
        ["Ferrule by DummVinci"]
    );
}

#[test]
fn no_em_dash() {
    for name in ["README.md", "docs/BRANDING.md"] {
        let text = read(name);
        assert!(!text.contains('\u{2014}'), "{name}");
        let prose = without_code_blocks(&text);
        assert!(
            !re("`[^`]*`").replace_all(&prose, "").contains(" -- "),
            "{name}"
        );
    }
}

#[test]
fn no_claims_beyond_the_evidence() {
    // BRANDING.md lists the banned wording on purpose.
    for pattern in BANNED {
        assert_eq!(all(&format!("(?i)({pattern})"), &readme()), [""; 0]);
    }
}

#[test]
fn license_section_states_mit_the_holder_and_the_history() {
    let license = flat(&section("License"));
    for needle in [
        "MIT License, see `LICENSE`.",
        xtask::license::COPYRIGHT_LINE,
        "must keep the copyright line",
        "`0843b72`",
        "keep their own licenses",
    ] {
        assert!(license.contains(needle), "{needle}");
    }
    assert!(readme().contains("![License: MIT](https://img.shields.io/badge/license-MIT-"));
    assert!(!re("(?i)written permission").is_match(&readme()));
}

#[test]
fn badges_match_the_repository() {
    let text = readme();
    let version = all(r#"(?m)^rust-version = "([\d.]+)""#, &read("Cargo.toml")).remove(0);
    for needle in [
        format!("badge/rust-{version}%2B-"),
        format!("Minimum Rust version {version}"),
        format!("cargo +{version} check"),
        "/actions/workflows/ci.yml/badge.svg".into(),
    ] {
        assert!(text.contains(&needle), "{needle}");
    }
}

#[test]
fn every_ci_job_is_documented() {
    let mut jobs = all(
        r"(?m)^  ([a-z][\w-]*):\n    (?:name|runs-on):",
        &read(".github/workflows/ci.yml"),
    );
    jobs.sort();
    assert_eq!(jobs, ["check", "deny", "msrv", "test", "tooling"]);
    for job in jobs {
        assert!(readme().contains(&format!("| `{job}` |")), "{job}");
    }
}

#[test]
fn named_paths_exist() {
    let text = readme();
    let mut paths = all(
        r"(?m)(?:^|[^\w/.<-])((?:crates|xtask|scripts|docs|assets|\.github)/[\w./-]*\w)",
        &text,
    );
    let single =
        r"`((?:Cargo|clippy|deny|rust-toolchain)\.toml|upstream\.json|LICENSE|AGENTS\.md)`";
    paths.extend(all(single, &text));
    assert!(paths.len() > 10);
    // `my-tool` is the example program that the generator would create.
    for path in paths.iter().filter(|p| !p.contains("my-tool")) {
        assert!(root().join(path).exists(), "{path}");
    }
}

#[test]
fn relative_links_and_anchors_resolve() {
    let text = readme();
    let headings = all("(?m)^#{1,6} (.+)$", &without_code_blocks(&text));
    let own: BTreeSet<_> = headings.iter().map(|h| slug(h)).collect();
    let mut targets = all(r"\]\(([^)\s]+)\)", &text);
    targets.extend(all(r#"(?:src|href)="([^"]+)""#, &text));
    assert!(targets.len() > 10);
    for target in targets.iter().filter(|t| !re("^https?://").is_match(t)) {
        let (path, fragment) = target.split_once('#').unwrap_or((target, ""));
        // `?raw=true` asks GitHub for the file itself.
        let path = path.split('?').next().unwrap();
        assert!(
            if path.is_empty() {
                own.contains(fragment)
            } else {
                root().join(path).exists()
            },
            "{target}"
        );
    }
}

#[test]
fn images_have_alternatives_and_sizes() {
    let text = readme();
    let images = all("(<img[^>]*>)", &text);
    // Hero, workflow, architecture and license art, each in a light and a dark version.
    assert_eq!(images.len(), 4);
    for tag in images {
        for attribute in [
            r#"alt="[^"]{40,}""#,
            r#"width="\d+""#,
            r#"height="\d+""#,
            r#"src="assets/art/[a-z]+-light\.svg""#,
        ] {
            assert!(re(attribute).is_match(&tag), "{attribute}: {tag}");
        }
    }
    let pictures = all("(?s)(<picture>.*?</picture>)", &text);
    assert_eq!(pictures.len(), 4);
    for picture in pictures {
        let light = all(r#"src="assets/art/([a-z]+)-light\.svg""#, &picture);
        let dark = r#"<source media="\(prefers-color-scheme: dark\)" srcset="assets/art/([a-z]+)-dark\.svg">"#;
        assert_eq!(light.len(), 1);
        assert_eq!(light, all(dark, &picture));
    }
    assert!(
        all(r"!\[([^\]]*)\]\(", &text)
            .iter()
            .all(|alt| alt.len() >= 2)
    );
    assert!(!re("(?i)<script|<iframe|<style").is_match(&text));
}

#[test]
fn diagrams_have_a_text_equivalent() {
    assert_eq!(readme().matches("```mermaid").count(), 2);
    assert!(readme().contains("In words:"));
}

#[test]
fn languages_are_stated_as_they_are() {
    let text = flat(&section("Languages and tooling"));
    assert!(text.contains("are Rust programs") && text.contains("is Rust too"));
    for path in files(&root()) {
        let foreign = path
            .extension()
            .is_some_and(|x| ["py", "sh", "ps1", "js", "ts"].iter().any(|s| x == *s));
        assert!(
            !foreign,
            "{} is a script in another language",
            relative(&root(), &path)
        );
    }
}

#[test]
fn protection_section_states_the_limit() {
    let text = flat(&section("Protection and its limits"));
    assert!(text.contains("can still be analyzed and reverse engineered"));
    assert!(text.contains("They do not stop anyone from analyzing it"));
}

#[test]
fn listed_documents_exist() {
    let documents = section("Documents");
    for path in all(r"\]\((docs/[\w.-]+\.md)\)", &documents) {
        assert!(root().join(&path).is_file(), "{path}");
    }
    for path in ["SECURITY.md", "docs/PROTECTION.md"] {
        assert!(
            documents.contains(&format!("]({path})")) && root().join(path).is_file(),
            "{path}"
        );
    }
}

#[test]
fn about_text_fits_github() {
    let branding = read("docs/BRANDING.md");
    let about = re(r"Description \((\d+) characters\):\n\n```text\n(.+)\n```")
        .captures(&branding)
        .unwrap();
    let text = &about[2];
    assert_eq!(text.chars().count(), about[1].parse::<usize>().unwrap());
    assert!(text.chars().count() <= 350, "longer than GitHub allows");
    assert!(text.contains("MIT license"));
}

#[test]
fn topics_and_tagline() {
    let branding = read("docs/BRANDING.md");
    let topics = all("`([^`]+)`", &all("Topics: (.+)", &branding)[0]);
    assert!(topics.iter().any(|t| t == "scaffolding"));
    assert!(!topics.iter().any(|t| t == "project-template"));
    let tagline = &all(r"\| Tagline \| (.+) \|", &branding)[0];
    assert!(readme().contains(&format!("\n{tagline}\n")));
}
