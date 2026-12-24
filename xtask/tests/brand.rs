// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! The mark and the README illustrations: well-formed, static, self-contained and described.
//!
//! Removed from generated programs together with the images.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use common::{files, re, read, root};
use xtask::util::relative;

const NAMESPACE: &str = "http://www.w3.org/2000/svg";
/// Elements the mark may use; anything else must be a conscious decision.
const MARK: [&str; 6] = ["svg", "title", "desc", "g", "path", "rect"];
const ART: [&str; 10] = [
    "svg", "title", "desc", "g", "path", "rect", "circle", "marker", "defs", "text",
];

struct Element {
    name: String,
    attributes: BTreeMap<String, String>,
    /// Character data directly inside.
    text: String,
}

impl Element {
    fn get(&self, name: &str) -> &str {
        self.attributes.get(name).map_or("", String::as_str)
    }
}

/// Elements in document order. Accepts comments and the plain part of XML that these files use and rejects everything else,
/// such as declarations, CDATA and entities other than the five predefined ones.
fn parse(text: &str) -> Result<Vec<Element>, String> {
    let tag = re(r#"^<([A-Za-z]+)((?:\s+[A-Za-z:-]+="[^"<]*")*)\s*(/?)>"#);
    let attribute = re(r#"([A-Za-z:-]+)="([^"]*)""#);
    let entity = re("^&(?:amp|lt|gt|quot|apos);");
    let (mut elements, mut open): (Vec<Element>, Vec<usize>) = (Vec::new(), Vec::new());
    let text = re("(?s)<!--.*?-->").replace_all(text, "");
    let mut rest = text.trim();
    while !rest.is_empty() {
        let error = || {
            Err(format!(
                "not plain XML: {:?}",
                rest.chars().take(60).collect::<String>()
            ))
        };
        if open.is_empty() && !elements.is_empty() {
            return error();
        }
        if let Some(found) = tag.captures(rest) {
            let mut attributes = BTreeMap::new();
            for pair in attribute.captures_iter(&found[2]) {
                if attributes
                    .insert(pair[1].to_owned(), pair[2].to_owned())
                    .is_some()
                {
                    return error();
                }
            }
            if found[3].is_empty() {
                open.push(elements.len());
            }
            elements.push(Element {
                name: found[1].to_owned(),
                attributes,
                text: String::new(),
            });
            rest = &rest[found[0].len()..];
            continue;
        }
        let Some(&current) = open.last() else {
            return error();
        };
        if let Some(after) = rest.strip_prefix(&format!("</{}>", elements[current].name)) {
            open.pop();
            rest = after;
            continue;
        }
        let length = entity
            .find(rest)
            .map_or_else(|| rest.find(['<', '&']).unwrap_or(rest.len()), |m| m.len());
        if length == 0 {
            return error();
        }
        elements[current].text += &rest[..length];
        rest = &rest[length..];
    }
    if open.is_empty() && !elements.is_empty() {
        Ok(elements)
    } else {
        Err("unclosed or empty document".into())
    }
}

fn image(path: &str) -> (String, Vec<Element>) {
    let text = read(path);
    let elements = parse(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    (text, elements)
}

fn art() -> Vec<String> {
    let mut found: Vec<_> = files(&root().join("assets/art"))
        .iter()
        .map(|p| relative(&root(), p))
        .collect();
    found.sort();
    found
}

/// Nothing that can run or fetch, and names for assistive technology.
fn check_static(path: &str, allowed: &[&str]) {
    let (text, elements) = image(path);
    assert_eq!(
        (elements[0].name.as_str(), elements[0].get("xmlns")),
        ("svg", NAMESPACE),
        "{path}"
    );
    for bad in [
        "<!doctype",
        "<!entity",
        "<?",
        "@import",
        "data:",
        "javascript:",
        "href",
        "base64",
        "\r",
    ] {
        assert!(!text.to_lowercase().contains(bad), "{path}: {bad:?}");
    }
    let urls: Vec<_> = re(r#"https?://[^"'\s<)]+"#)
        .find_iter(&text)
        .map(|m| m.as_str())
        .collect();
    assert_eq!(urls, [NAMESPACE], "{path}");
    for reference in re(r"url\(([^)]*)\)").captures_iter(&text) {
        assert!(reference[1].starts_with('#'), "{path}: {}", &reference[0]);
    }
    let mut ids = BTreeSet::new();
    for element in &elements {
        assert!(
            allowed.contains(&element.name.as_str()),
            "{path}: <{}>",
            element.name
        );
        for name in element.attributes.keys() {
            assert!(
                !name.to_lowercase().starts_with("on") && name != "src" && name != "style",
                "{path}: {name}"
            );
        }
        assert!(
            element.get("id").is_empty() || ids.insert(element.get("id")),
            "{path}: repeated id"
        );
    }
    let only = |name: &str| {
        elements
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("{path}: no {name}"))
    };
    let (title, desc) = (only("title"), only("desc"));
    assert!(
        !title.text.trim().is_empty() && desc.text.len() > 40,
        "{path}"
    );
    assert_eq!(elements[0].get("role"), "img", "{path}");
    assert_eq!(
        elements[0].get("aria-labelledby"),
        format!("{} {}", title.get("id"), desc.get("id")),
        "{path}"
    );
    assert!(!elements[0].get("viewBox").is_empty(), "{path}");
}

#[test]
fn scanner_rejects_what_is_not_plain_xml() {
    assert_eq!(
        parse("<svg a=\"1\"><g/><text>a &amp; b</text></svg>\n").unwrap()[2].text,
        "a &amp; b"
    );
    for bad in [
        "",
        "text",
        "<svg>",
        "<svg></g></svg>",
        "<svg/><svg/>",
        "<svg><g></svg></g>",
        "<svg a=1/>",
        "<svg a=\"1\" a=\"2\"/>",
        "<!DOCTYPE svg><svg/>",
        "<?xml version=\"1.0\"?><svg/>",
        "<svg><!-- x </svg>",
        "<svg>&x;</svg>",
        "<svg><![CDATA[x]]></svg>",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn mark_is_static_and_described() {
    let path = "assets/ferrule.svg";
    check_static(path, &MARK);
    let (text, elements) = image(path);
    assert_eq!(elements[0].get("viewBox"), "0 0 128 128");
    assert_eq!(
        elements.iter().find(|e| e.name == "title").unwrap().text,
        "Ferrule by DummVinci"
    );
    assert!(
        !re(r"(?i)\burl\(|@font-face|font-family|\.(?:png|jpe?g|gif|webp|woff2?)\b")
            .is_match(&text)
    );
    let colour = re("^(?:none|#[0-9A-Fa-f]{6})$");
    let colours: Vec<_> = elements
        .iter()
        .flat_map(|e| [e.get("fill"), e.get("stroke")])
        .filter(|c| !c.is_empty())
        .collect();
    assert!(
        !colours.is_empty() && colours.iter().all(|c| colour.is_match(c)),
        "{colours:?}"
    );
    assert!(fs::metadata(root().join(path)).unwrap().len() < 4096);
}

#[test]
fn art_is_static_and_described() {
    let kinds = ["architecture", "flow", "hero", "license"];
    let expected: Vec<_> = kinds
        .iter()
        .flat_map(|k| ["dark", "light"].map(|theme| format!("assets/art/{k}-{theme}.svg")))
        .collect();
    assert_eq!(art(), expected);
    for path in art() {
        check_static(&path, &ART);
    }
}

#[test]
fn art_makes_no_claims_the_repository_cannot_back() {
    let banned = re(
        r"(?i)open[- ]source|\bMIT\b|rust-only|unbreakable|cannot be (?:copied|analy[sz]ed)|secure|hardened|python|\.py\b",
    );
    // Denials and facts that may stay.
    let allowed =
        re(r"(?i)open[- ]source license|not an open-source|prior\s+MIT|MIT versions|earlier MIT");
    for path in art() {
        let text = read(&path);
        for found in banned.find_iter(&text) {
            let before: String = text[..found.start()].chars().rev().take(30).collect();
            let before: String = before.chars().rev().collect();
            let context: String = before
                + &text[found.start()..]
                    .chars()
                    .take(found.len() + 40)
                    .collect::<String>();
            assert!(allowed.is_match(&context), "{path}: {context}");
        }
    }
}
