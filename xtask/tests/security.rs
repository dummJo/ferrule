// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! Reporting instructions stay consistent with the channels the owner has checked.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use common::{flat, re, read, root};

/// `SECURITY.md` in lower case, without markup, on one line.
fn policy() -> String {
    flat(&read("SECURITY.md").replace(['`', '*'], "").to_lowercase())
}

#[test]
fn scope_and_private_contact() {
    let (text, policy) = (read("SECURITY.md"), policy());
    assert!(policy.contains("latest commit on main"));
    assert!(text.contains("https://github.com/dummJo"));
    assert!(!text.contains('@'));
    assert!(policy.contains("send reports privately"));
    assert!(policy.contains("do not post vulnerability details or secrets in public issues"));
}

#[test]
fn no_inactive_reporting_channel() {
    let policy = policy();
    // The owner checked the template, not its copies.
    if root().join("docs/BRANDING.md").is_file() {
        assert!(policy.contains("private vulnerability reporting is currently not enabled"));
        assert!(policy.contains("secret scanning is currently not enabled"));
    }
    let channel = re(r"\b(?:private[- ]vulnerability[- ]reporting|security[- ]advisor(?:y|ies))\b");
    let denial = re(r"^ (?:is|are) currently not enabled\b");
    for found in channel.find_iter(&policy) {
        assert!(
            denial.is_match(&policy[found.end()..]),
            "{} is offered",
            found.as_str()
        );
    }
    let link = re("security/advisories|report a vulnerability|private-vulnerability-reporting");
    assert!(!link.is_match(&policy));
}

#[test]
fn no_service_or_payment_promises() {
    let disclaimers = "this template is not a product with an sla. no response time is promised. no bounty is offered.";
    let policy = policy();
    assert!(policy.contains(disclaimers));
    let promise = re(
        r"\b(?:slas?|service[- ]level|bount\w*|rewards?|respond\w*|response\w*|repl(?:y|ies)|acknowledg\w*|within|hours?|days?|weeks?|guarantee\w*)\b",
    );
    assert_eq!(
        promise
            .find(&policy.replace(disclaimers, ""))
            .map(|m| m.as_str().to_owned()),
        None
    );
}

#[test]
fn no_claim_of_preventing_analysis() {
    let claim = re(
        r"reverse[- ]?engineer|decompil|disassembl|anti[- ]?(?:analysis|debug)|(?:prevent|block|stop|resist)\w* (?:\w+ )*analysis|cannot be analy[sz]ed|invisible",
    );
    assert_eq!(claim.find(&policy()).map(|m| m.as_str().to_owned()), None);
}
