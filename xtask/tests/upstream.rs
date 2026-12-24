// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! The upstream check. Offline: every request is faked.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::cell::{Cell, RefCell};
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use common::{read, xtask};
use serde_json::{Value, json};
use xtask::upstream::{
    EXIT_CHECK, EXIT_INTERNAL, EXIT_OK, EXIT_UNKNOWN, EXIT_USAGE, Kind, MAX_ATTEMPTS, PIN_FILE,
    Report, Response, bump, check, exit_code, get, parse_response, repo_slug, version_key,
};

const API: &str = "https://api.github.com/x";

fn tool() -> Value {
    json!({
        "repo": "owner/tool", "kind": "crates", "crate": "tool", "pinned": "1.0.0", "license": "MIT",
        "install": "cargo install tool", "local_cmd": null,
    })
}

fn crate_doc() -> Value {
    json!({
        "crate": {
            "max_stable_version": "1.0.0", "newest_version": "1.0.0", "repository": "https://github.com/Owner/tool",
        },
        "versions": [{ "num": "1.0.0", "license": "MIT" }],
    })
}

fn newer() -> Value {
    let mut doc = crate_doc();
    doc["crate"]["max_stable_version"] = json!("1.1.0");
    doc
}

fn github_doc() -> Value {
    json!({ "full_name": "owner/tool", "archived": false, "fork": false, "license": { "spdx_id": "MIT" } })
}

/// Check the tool against these answers of crates.io and GitHub, with `local` as the installed version.
fn checked(
    krate: &Result<Value, String>,
    github: &Result<Value, String>,
    local: Option<&str>,
) -> Report {
    let fetch = |url: &str| {
        if url.contains("api.github.com") {
            github.clone()
        } else {
            krate.clone()
        }
    };
    check("tool", &tool(), &fetch, &|_| local.map(str::to_owned))
}

fn down() -> Result<Value, String> {
    Err("api.github.com: HTTP 403 (rate limited)".into())
}

fn kinds(report: &Report) -> Vec<Kind> {
    report.findings.iter().map(|(kind, _)| *kind).collect()
}

fn answer(status: u16, headers: &[(&str, &str)], body: &str) -> Response {
    let headers = headers
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
        .collect();
    Response {
        status,
        headers,
        body: body.into(),
    }
}

/// Result, number of requests and waits when the server gives these answers in order.
fn requested(answers: Vec<Result<Response, String>>) -> (Result<Value, String>, u64, Vec<u64>) {
    let (calls, answers, sleeps) = (
        Cell::new(0),
        RefCell::new(answers.into_iter()),
        RefCell::new(vec![]),
    );
    let send = |_: &str| {
        calls.set(calls.get() + 1);
        answers.borrow_mut().next().unwrap()
    };
    let result = get(API, false, &send, &|seconds| {
        sleeps.borrow_mut().push(seconds);
    });
    (result, calls.get(), sleeps.into_inner())
}

#[test]
fn versions_compare_by_release_numbers() {
    assert_eq!(version_key("1.0.0+5"), version_key("1.0.0"));
    assert_eq!(version_key("2.1.0-rc.1"), [2, 1, 0]);
    assert!(version_key("1.10.0") > version_key("1.9.9"));
}

#[test]
fn repository_slugs() {
    for url in [
        "https://github.com/Morluto/rea",
        "git+https://github.com/morluto/rea.git",
        concat!("git", "@github.com:morluto/rea.git"),
        "https://github.com/morluto/rea/",
        "https://github.com/morluto/rea#readme",
    ] {
        assert_eq!(repo_slug(url).as_deref(), Some("morluto/rea"), "{url}");
    }
    assert_eq!(repo_slug("https://example.com/x"), None);
}

#[test]
fn long_rate_limit_is_reported_not_waited_for() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let reset = (now + 3000).to_string();
    let limited = answer(
        403,
        &[
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", &reset),
        ],
        "",
    );
    let (result, calls, sleeps) = requested(vec![Ok(limited)]);
    let error = result.unwrap_err();
    assert!(
        error.contains("rate limited, no GitHub token") && error.contains("resets in"),
        "{error}"
    );
    assert_eq!((calls, sleeps), (1, vec![]));
}

#[test]
fn short_rate_limit_and_server_errors_are_retried() {
    let (result, _, sleeps) = requested(vec![
        Ok(answer(429, &[("retry-after", "3")], "")),
        Ok(answer(200, &[], "{\"a\": 1}")),
    ]);
    assert_eq!((result, sleeps), (Ok(json!({ "a": 1 })), vec![3]));
    let (result, calls, _) = requested(vec![Ok(answer(502, &[], "")), Ok(answer(200, &[], "{}"))]);
    assert_eq!((result, calls), (Ok(json!({})), 2));
}

#[test]
fn plain_refusal_is_not_retried() {
    let (result, calls, _) = requested(vec![Ok(answer(403, &[], ""))]);
    assert_eq!((result, calls), (Err("api.github.com: HTTP 403".into()), 1));
}

#[test]
fn network_errors_and_bad_json_are_retried_then_reported() {
    let failures = (0..MAX_ATTEMPTS)
        .map(|_| Err("Connection was reset".into()))
        .collect();
    let (result, calls, _) = requested(failures);
    assert_eq!(
        (result, calls),
        (
            Err("api.github.com: Connection was reset".into()),
            MAX_ATTEMPTS
        )
    );
    let (result, calls, _) = requested(
        (0..MAX_ATTEMPTS)
            .map(|_| Ok(answer(200, &[], "<html>")))
            .collect(),
    );
    assert!(result.unwrap_err().contains("malformed JSON"));
    assert_eq!(calls, MAX_ATTEMPTS);
}

#[test]
fn responses_keep_the_last_header_block() {
    let raw = b"HTTP/1.1 200 Connection established\r\n\r\nHTTP/2 301 \r\nlocation: /b\r\n\r\n\
                HTTP/2 403 \r\nX-RateLimit-Remaining: 0\r\n\r\n{\"a\":\r\n\r\n1}";
    let response = parse_response(raw).unwrap();
    assert_eq!(response.status, 403);
    assert_eq!(
        response.headers,
        [("x-ratelimit-remaining".to_owned(), "0".to_owned())]
    );
    assert_eq!(response.body, b"{\"a\":\r\n\r\n1}");
    for bad in [&b""[..], b"{}", b"HTTP/2 200\r\n", b"HTTP/2 abc\r\n\r\n"] {
        assert!(parse_response(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn clean_tool_is_ok() {
    let r = checked(&Ok(crate_doc()), &Ok(github_doc()), None);
    assert_eq!((r.state(), r.findings.len(), r.errors.len()), ("OK", 0, 0));
    assert_eq!(exit_code(&[r]), EXIT_OK);
}

#[test]
fn failed_lookups_are_unknown_not_findings() {
    let r = checked(&Ok(crate_doc()), &down(), None);
    assert_eq!((r.state(), r.findings.len()), ("UNKNOWN", 0));
    assert_eq!(r.latest.as_deref(), Some("1.0.0")); // the registry's answer survives
    assert_eq!(exit_code(&[r]), EXIT_UNKNOWN);
    let r = checked(&Err("crates.io: HTTP 503".into()), &Ok(github_doc()), None);
    assert_eq!((r.state(), r.latest), ("UNKNOWN", None));
    assert_eq!(
        checked(&Ok(json!({ "nope": 1 })), &Ok(github_doc()), None).state(),
        "UNKNOWN"
    );
    assert_eq!(
        checked(&Ok(crate_doc()), &Ok(json!([])), None).state(),
        "UNKNOWN"
    );
}

#[test]
fn newer_version_counts_even_when_github_is_down() {
    let r = checked(&Ok(newer()), &down(), None);
    assert_eq!((r.state(), kinds(&r)), ("CHECK", vec![Kind::Newer]));
    let clean = checked(&Ok(crate_doc()), &down(), None);
    assert_eq!(exit_code(&[clean, r]), EXIT_CHECK);
}

#[test]
fn identity_findings() {
    for (key, value, text) in [
        ("archived", json!(true), "archived"),
        ("fork", json!(true), "fork"),
        ("full_name", json!("other/tool"), "moved or renamed"),
        (
            "license",
            json!({ "spdx_id": "GPL-3.0" }),
            "license changed",
        ),
        ("license", json!(null), "license changed: MIT -> none"),
    ] {
        let mut github = github_doc();
        github[key] = value;
        let r = checked(&Ok(crate_doc()), &Ok(github), None);
        assert_eq!(
            (r.state(), kinds(&r)),
            ("CHECK", vec![Kind::Identity]),
            "{text}"
        );
        assert!(r.findings[0].1.contains(text), "{:?}", r.findings);
    }
}

#[test]
fn registry_metadata_is_checked_too() {
    let mut doc = crate_doc();
    doc["crate"]["repository"] = json!("https://github.com/evil/tool");
    assert_eq!(
        kinds(&checked(&Ok(doc), &Ok(github_doc()), None)),
        [Kind::Identity]
    );
    let mut doc = crate_doc();
    doc["versions"][0]["license"] = json!("GPL-3.0");
    assert_eq!(kinds(&checked(&Ok(doc), &down(), None)), [Kind::Identity]);
}

#[test]
fn npm_packages() {
    let mut pin = tool();
    pin["kind"] = json!("npm");
    pin["npm"] = json!("tool");
    let fetch = |url: &str| match url {
        "https://registry.npmjs.org/tool/latest" => Ok(json!({
            "version": "1.2.0", "license": "MIT", "repository": { "url": "git+https://github.com/owner/tool.git" },
        })),
        "https://api.github.com/repos/owner/tool" => Ok(github_doc()),
        other => Err(other.to_owned()),
    };
    let r = check("tool", &pin, &fetch, &|_| None);
    assert_eq!(
        (r.latest.as_deref(), kinds(&r), r.errors.len()),
        (Some("1.2.0"), vec![Kind::Newer], 0)
    );
}

#[test]
fn local_version() {
    let missing = checked(&Ok(crate_doc()), &Ok(github_doc()), Some("not installed"));
    assert_eq!((missing.state(), missing.notes.len()), ("OK", 1));
    assert_eq!(
        kinds(&checked(&Ok(crate_doc()), &Ok(github_doc()), Some("0.9.0"))),
        [Kind::Local]
    );
    assert_eq!(
        checked(&Ok(crate_doc()), &Ok(github_doc()), Some("1.0.0")).state(),
        "OK"
    );
}

#[test]
fn bump_records_a_newer_version() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(PIN_FILE);
    let mut pins = json!({ "z_first": 1, "tools": { "tool": tool() } });
    bump(
        &file,
        &mut pins,
        &checked(&Ok(newer()), &Ok(github_doc()), None),
        false,
    )
    .unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains('\r') && text.ends_with("}\n"));
    assert!(
        text.find("z_first") < text.find("tools"),
        "key order changed"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()["tools"]["tool"]["pinned"],
        "1.1.0"
    );
}

#[test]
fn bump_is_refused_unless_forced() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(PIN_FILE);
    let mut pins = json!({ "tools": { "tool": tool() } });
    let mut archived = github_doc();
    archived["archived"] = json!(true);
    let suspicious = checked(&Ok(newer()), &Ok(archived), None);
    for (report, reason) in [
        (&suspicious, "archived"),
        (&checked(&Ok(newer()), &down(), None), "unverified"),
    ] {
        let (code, error) = bump(&file, &mut pins, report, false).unwrap_err();
        assert_eq!(code, EXIT_CHECK);
        assert!(error.to_string().contains(reason), "{error}");
        assert!(!file.exists());
    }
    assert!(bump(&file, &mut pins, &suspicious, true).is_ok());
    let unknown = checked(&Err("x".into()), &down(), None);
    assert_eq!(
        bump(&file, &mut pins, &unknown, true).unwrap_err().0,
        EXIT_UNKNOWN
    );
    assert_eq!(
        bump(&file, &mut json!({}), &suspicious, true)
            .unwrap_err()
            .0,
        EXIT_INTERNAL
    );
}

#[test]
fn usage_errors_do_not_look_like_unknown() {
    for args in [
        &["upstream", "--nope"][..],
        &["upstream", "--bump", "no-such-tool"],
        &["upstream", "--force"],
        &[],
    ] {
        assert_eq!(
            xtask(args).status.code(),
            Some(i32::from(EXIT_USAGE)),
            "{args:?}"
        );
    }
}

#[test]
fn every_pin_can_be_evaluated() {
    let pins: Value = serde_json::from_str(&read(PIN_FILE)).unwrap();
    let tools = pins["tools"].as_object().unwrap();
    assert!(!tools.is_empty());
    for (name, tool) in tools {
        let package = match tool["kind"].as_str() {
            Some("npm") => &tool["npm"],
            Some("crates") => &tool["crate"],
            other => panic!("{name}: kind {other:?} is not supported"),
        };
        assert!(
            package.as_str().is_some_and(|p| !p.is_empty()),
            "{name}: no registry package name"
        );
        assert!(
            !version_key(tool["pinned"].as_str().unwrap()).is_empty(),
            "{name}: pinned must be a version"
        );
    }
}
