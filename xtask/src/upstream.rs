// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! Check that the external tools this workspace relies on are still current and still the same project.
//!
//! Each tool ends in exactly one state:
//!
//! - `OK`: the pinned version is current and the upstream identity checks pass;
//! - `CHECK`: a real finding, such as a newer version, or a repository that moved, was archived or changed license;
//! - `UNKNOWN`: a lookup failed (rate limit, network, bad response), so the state could not be decided.
//!
//! Exit codes with `--strict` (without it the code is 0 unless the command itself breaks): 0 all OK, 1 at least one
//! CHECK, 2 no CHECK but at least one UNKNOWN, 3 internal error, 64 bad command line.
//!
//! A failed lookup is never reported as CHECK. When the GitHub API is unavailable the registry's repository URL and
//! license are used instead. Archived, fork and rename checks need GitHub, so the tool then stays UNKNOWN unless the
//! registry already shows a real problem.
//!
//! Requests go through the `curl` command: a TLS stack in Rust would pull in crates that compile C or assembly.
//! GitHub token, first match wins: `GITHUB_TOKEN`, `GH_TOKEN`, `gh auth token`.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, fs, thread};

use anyhow::{Context, Result, anyhow};
use regex::Regex;
use serde_json::{Value, json};

use crate::util::{literal_regex, output_within, read};

/// File with the reviewed versions, in the root.
pub const PIN_FILE: &str = "upstream.json";
/// Identifies this check to the registries.
pub const USER_AGENT: &str = "ferrule-upstream-check (https://github.com/dummJo/ferrule)";
/// Requests per lookup before giving up.
pub const MAX_ATTEMPTS: u64 = 3;
/// Seconds; a longer rate-limit reset is reported instead of waited for.
const MAX_WAIT: u64 = 20;

/// Every tool is current.
pub const EXIT_OK: u8 = 0;
/// At least one real finding.
pub const EXIT_CHECK: u8 = 1;
/// A lookup failed and nothing else was found.
pub const EXIT_UNKNOWN: u8 = 2;
/// The command itself broke.
pub const EXIT_INTERNAL: u8 = 3;
/// Bad command line.
pub const EXIT_USAGE: u8 = 64;

/// Options of `cargo xtask upstream`.
#[derive(Debug, clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a command line switch"
)]
pub struct Options {
    /// Exit with 1 on CHECK and 2 on UNKNOWN.
    #[arg(long)]
    strict: bool,
    /// Machine readable output.
    #[arg(long)]
    json: bool,
    /// Ignore locally installed tools (for CI).
    #[arg(long)]
    no_local: bool,
    /// Record the latest version of this tool as reviewed.
    #[arg(long, value_name = "NAME")]
    bump: Option<String>,
    /// Bump even though the check is not clean.
    #[arg(long, requires = "bump")]
    force: bool,
}

/// What a finding questions. Only [`Kind::Newer`] may be bumped without `--force`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The upstream published a newer version.
    Newer,
    /// The project may not be the one that was reviewed.
    Identity,
    /// The installed copy is outdated.
    Local,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Newer => "newer",
            Self::Identity => "identity",
            Self::Local => "local",
        }
    }
}

/// Result of checking one tool.
#[derive(Debug, Default)]
pub struct Report {
    /// Name in the pin file.
    pub name: String,
    /// Reviewed version.
    pub pinned: String,
    /// Latest version, when the registry answered.
    pub latest: Option<String>,
    /// Local version, `not installed` or `unknown`; none when it was not looked for.
    pub installed: Option<String>,
    /// Last push according to GitHub.
    pub pushed_at: Option<String>,
    /// Real findings.
    pub findings: Vec<(Kind, String)>,
    /// Failed lookups.
    pub errors: Vec<String>,
    /// Remarks that are neither.
    pub notes: Vec<String>,
}

impl Report {
    /// `CHECK`, `UNKNOWN` or `OK`.
    #[must_use]
    pub fn state(&self) -> &'static str {
        if !self.findings.is_empty() {
            "CHECK"
        } else if !self.errors.is_empty() {
            "UNKNOWN"
        } else {
            "OK"
        }
    }

    fn found(&mut self, kind: Kind, message: String) {
        self.findings.push((kind, message));
    }

    fn to_json(&self) -> Value {
        let mut doc = json!({
            "name": self.name,
            "pinned": self.pinned,
            "problems": self.findings.iter().map(|(_, m)| m).collect::<Vec<_>>(),
            "kinds": self.findings.iter().map(|(k, _)| k.name()).collect::<Vec<_>>(),
            "errors": self.errors,
            "notes": self.notes,
        });
        for (key, value) in [
            ("latest", &self.latest),
            ("pushed_at", &self.pushed_at),
            ("installed", &self.installed),
        ] {
            if let Some(value) = value {
                doc[key] = json!(value);
            }
        }
        doc["state"] = json!(self.state());
        doc
    }
}

/// An HTTP answer, whatever its status.
#[derive(Debug, Clone, Default)]
pub struct Response {
    /// Status code.
    pub status: u16,
    /// Header names in lower case, with their values.
    pub headers: Vec<(String, String)>,
    /// Body bytes.
    pub body: Vec<u8>,
}

impl Response {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// Whether this is a rate limit, and the seconds to wait before a retry (none when retrying is pointless).
    fn retry(&self) -> (bool, Option<u64>) {
        let number = |name| self.header(name).and_then(|v| v.parse::<u64>().ok());
        let limited = self.status == 429
            || (self.status == 403
                && (self.header("x-ratelimit-remaining") == Some("0")
                    || self.header("retry-after").is_some()));
        if limited {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let reset = || number("x-ratelimit-reset").map(|at| at.saturating_sub(now) + 1);
            return (true, number("retry-after").or_else(reset));
        }
        (
            false,
            matches!(self.status, 500 | 502 | 503 | 504).then_some(2),
        )
    }
}

/// Split `curl --include` output into the last header block and the body.
///
/// Redirects and proxies put earlier header blocks in front. The bodies read here are JSON and never start with
/// `HTTP/`.
///
/// # Errors
///
/// Fails when the output does not hold a complete HTTP answer.
pub fn parse_response(mut raw: &[u8]) -> Result<Response, String> {
    let mut last = None;
    while raw.starts_with(b"HTTP/") {
        let end = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("incomplete HTTP header")?;
        last = Some(String::from_utf8_lossy(&raw[..end]).into_owned());
        raw = &raw[end + 4..];
    }
    let head = last.ok_or("no HTTP answer")?;
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok());
    Ok(Response {
        status: status.ok_or("malformed HTTP status")?,
        headers: lines
            .filter_map(|l| l.split_once(':'))
            .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_owned()))
            .collect(),
        body: raw.to_vec(),
    })
}

/// Send one GET request with `curl`.
fn send(url: &str, token: Option<&str>) -> Result<Response, String> {
    let mut child = Command::new("curl")
        // --disable must come first: it ignores the user's own curl configuration.
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--location",
            "--include",
            "--max-time",
            "30",
        ])
        .args([
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--user-agent",
            USER_AGENT,
        ])
        .args([
            "--header",
            "Accept: application/json",
            "--config",
            "-",
            "--url",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if let (Some(mut stdin), Some(token)) = (child.stdin.take(), token) {
        // Through standard input, so the token never shows up in the process list.
        writeln!(stdin, "header = \"Authorization: Bearer {token}\"")
            .map_err(|e| format!("curl: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    parse_response(&out.stdout)
}

/// GET `url` as JSON through `send`. Retries short rate limits, 5xx and network errors.
///
/// # Errors
///
/// Fails with the host and the reason. That says nothing about the tool being bad.
pub fn get(
    url: &str,
    has_token: bool,
    send: &dyn Fn(&str) -> Result<Response, String>,
    sleep: &dyn Fn(u64),
) -> Result<Value, String> {
    let host = url
        .split("//")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or(url);
    let mut reason = String::new();
    for attempt in 1..=MAX_ATTEMPTS {
        let wait = match send(url) {
            Ok(response) if (200..300).contains(&response.status) => {
                match serde_json::from_slice(&response.body) {
                    Ok(doc) => return Ok(doc),
                    Err(e) => {
                        reason = format!("malformed JSON: {e}");
                        attempt
                    }
                }
            }
            Ok(response) => {
                let (limited, wait) = response.retry();
                reason = format!("HTTP {}", response.status);
                if limited {
                    reason += if has_token {
                        " (rate limited)"
                    } else {
                        " (rate limited, no GitHub token found)"
                    };
                }
                match wait {
                    None => break,
                    Some(wait) if wait > MAX_WAIT => {
                        reason = format!("{reason}, resets in {wait}s");
                        break;
                    }
                    Some(wait) => wait,
                }
            }
            Err(e) => {
                reason = e;
                attempt
            }
        };
        if attempt < MAX_ATTEMPTS {
            sleep(wait);
        }
    }
    Err(format!("{host}: {reason}"))
}

/// Token from the environment, else from the GitHub CLI.
fn github_token() -> Option<String> {
    let set = |name| env::var(name).ok().filter(|v| !v.is_empty());
    let token = set("GITHUB_TOKEN")
        .or_else(|| set("GH_TOKEN"))
        .or_else(|| {
            let (ok, text) = output_within(
                Command::new("gh").args(["auth", "token"]),
                Duration::from_secs(10),
            )?;
            ok.then(|| text.trim().to_owned())
        })?;
    // Anything else could break out of the quoted curl configuration line.
    let clean = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
    Some(token).filter(|t| !t.is_empty() && t.chars().all(clean))
}

/// Comparable numeric part of a version; ignores `-prerelease` and `+build`.
#[must_use]
pub fn version_key(version: &str) -> Vec<u64> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"[0-9]+"));
    let release = version.split(['-', '+']).next().unwrap_or_default();
    NUMBER
        .find_iter(release)
        .take(4)
        .filter_map(|n| n.as_str().parse().ok())
        .collect()
}

/// Lowercase `owner/name` from a GitHub URL as found in registry metadata.
#[must_use]
pub fn repo_slug(url: &str) -> Option<String> {
    static SLUG: LazyLock<Regex> = LazyLock::new(|| {
        literal_regex(r"github\.com[/:]([^/\s]+)/([^/\s#?]+?)(?:\.git)?/?(?:[#?].*)?$")
    });
    SLUG.captures(url)
        .map(|m| format!("{}/{}", &m[1], &m[2]).to_lowercase())
}

fn text<'a>(doc: &'a Value, path: &str) -> Option<&'a str> {
    doc.pointer(path).and_then(Value::as_str)
}

fn required(doc: &Value, path: &str) -> Result<String, String> {
    text(doc, path)
        .map(str::to_owned)
        .ok_or_else(|| format!("unexpected response: no {path}"))
}

/// Latest version, repository URL and license.
type Metadata = (String, Option<String>, Option<String>);

fn registry(tool: &Value, fetch: &Fetch<'_>) -> Result<Metadata, String> {
    if text(tool, "/kind") == Some("crates") {
        let doc = fetch(&format!(
            "https://crates.io/api/v1/crates/{}",
            required(tool, "/crate")?
        ))?;
        let latest = required(&doc, "/crate/max_stable_version")
            .or_else(|_| required(&doc, "/crate/newest_version"))?;
        let versions = doc
            .get("versions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        let license = versions
            .filter(|v| text(v, "/num") == Some(&latest))
            .find_map(|v| text(v, "/license"));
        let license = license.map(str::to_owned);
        return Ok((
            latest,
            text(&doc, "/crate/repository").map(str::to_owned),
            license,
        ));
    }
    let doc = fetch(&format!(
        "https://registry.npmjs.org/{}/latest",
        required(tool, "/npm")?
    ))?;
    let repo = text(&doc, "/repository/url")
        .or_else(|| text(&doc, "/repository"))
        .map(str::to_owned);
    Ok((
        required(&doc, "/version")?,
        repo,
        text(&doc, "/license").map(str::to_owned),
    ))
}

fn installed(tool: &Value) -> Option<String> {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"[0-9]+\.[0-9]+\.[0-9]+"));
    let cmd: Vec<&str> = tool
        .get("local_cmd")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let (program, args) = cmd.split_first()?;
    let Some((_, out)) = output_within(Command::new(program).args(args), Duration::from_secs(20))
    else {
        return Some("not installed".into());
    };
    Some(
        VERSION
            .find(&out)
            .map_or("unknown", |m| m.as_str())
            .to_owned(),
    )
}

/// Looks up a URL as JSON, or says why it could not.
pub type Fetch<'a> = dyn Fn(&str) -> Result<Value, String> + 'a;

/// Evaluate one tool. `probe` returns the locally installed version, or none to skip that check.
#[must_use]
pub fn check(
    name: &str,
    tool: &Value,
    fetch: &Fetch<'_>,
    probe: &dyn Fn(&Value) -> Option<String>,
) -> Report {
    let field = |path: &str| text(tool, path).unwrap_or_default().to_owned();
    let (pinned, repo, license) = (field("/pinned"), field("/repo"), field("/license"));
    let mut r = Report {
        name: name.into(),
        pinned: pinned.clone(),
        ..Report::default()
    };
    let (latest, registry_repo, registry_license) = match registry(tool, fetch) {
        Ok(found) => found,
        Err(e) => {
            r.errors.push(format!("registry lookup failed: {e}"));
            return r;
        }
    };
    r.latest = Some(latest.clone());
    if version_key(&latest) > version_key(&pinned) {
        r.found(
            Kind::Newer,
            format!("newer upstream {latest} (reviewed {pinned})"),
        );
    }
    match registry_repo.as_deref().and_then(repo_slug) {
        None => {
            let listed = registry_repo.unwrap_or_else(|| "none".into());
            r.notes
                .push(format!("registry lists no GitHub repository ({listed})"));
        }
        Some(slug) if slug != repo.to_lowercase() => {
            r.found(
                Kind::Identity,
                format!("registry points to {slug}, expected {repo}"),
            );
        }
        Some(_) => {}
    }

    let github = fetch(&format!("https://api.github.com/repos/{repo}"));
    match github.and_then(|doc| Ok((required(&doc, "/full_name")?, doc))) {
        Err(e) => {
            r.errors.push(format!(
                "GitHub lookup failed: {e}; archived/fork/rename not checked"
            ));
            if let Some(now) = registry_license.filter(|l| *l != license) {
                r.found(
                    Kind::Identity,
                    format!("license changed: {license} -> {now} (per registry)"),
                );
            }
        }
        Ok((full_name, doc)) => {
            r.pushed_at = text(&doc, "/pushed_at").map(str::to_owned);
            if full_name.to_lowercase() != repo.to_lowercase() {
                r.found(
                    Kind::Identity,
                    format!("repo moved or renamed: now {full_name}"),
                );
            }
            let flag = |name| doc.get(name).and_then(Value::as_bool) == Some(true);
            if flag("archived") {
                r.found(Kind::Identity, "upstream repo is archived".into());
            }
            if flag("fork") {
                let message = "upstream repo is a fork; verify you are on the canonical project";
                r.found(Kind::Identity, message.into());
            }
            let now = text(&doc, "/license/spdx_id").unwrap_or("none");
            if now != license {
                r.found(
                    Kind::Identity,
                    format!("license changed: {license} -> {now}"),
                );
            }
        }
    }

    if let Some(local) = probe(tool) {
        let install = field("/install");
        if matches!(local.as_str(), "not installed" | "unknown") {
            r.notes.push(format!("local install: {local} ({install})"));
        } else if version_key(&local) < version_key(&latest) {
            r.found(
                Kind::Local,
                format!("local {local} is older than {latest} ({install})"),
            );
        }
        r.installed = Some(local);
    }
    r
}

/// Exit code of `--strict` for these results.
#[must_use]
pub fn exit_code(results: &[Report]) -> u8 {
    let any = |state| results.iter().any(|r| r.state() == state);
    if any("CHECK") {
        EXIT_CHECK
    } else if any("UNKNOWN") {
        EXIT_UNKNOWN
    } else {
        EXIT_OK
    }
}

fn human(results: &[Report]) -> String {
    let mut lines = Vec::new();
    for r in results {
        let latest = r.latest.as_deref().unwrap_or("?");
        let installed = r
            .installed
            .as_ref()
            .map(|v| format!(", installed {v}"))
            .unwrap_or_default();
        lines.push(format!(
            "[{}] {}: pinned {}, latest {latest}{installed}",
            r.state(),
            r.name,
            r.pinned
        ));
        lines.extend(r.findings.iter().map(|(_, m)| format!("      - {m}")));
        lines.extend(r.errors.iter().map(|m| format!("      ? {m}")));
        lines.extend(r.notes.iter().map(|m| format!("      . {m}")));
    }
    if results.iter().any(|r| r.state() == "CHECK") {
        lines.push(
            "\nCHECK: read the upstream changelog. For 'newer upstream', upgrade, then \
             `cargo xtask upstream --bump <name>`. Any other problem questions the project itself: investigate \
             before you use or bump it (--bump refuses without --force)."
                .into(),
        );
    }
    if results.iter().any(|r| r.state() == "UNKNOWN") {
        lines.push(
            "\nUNKNOWN: a lookup failed, so this is not a finding. Retry later; to avoid GitHub rate limits set \
             GITHUB_TOKEN or run `gh auth login`."
                .into(),
        );
    }
    lines.join("\n")
}

/// Record the latest version in `report` as reviewed, in `file`.
///
/// # Errors
///
/// Fails with the exit code and the reason when the version is unknown or, without `force`, when the check found
/// anything but a newer version.
pub fn bump(
    file: &Path,
    pins: &mut Value,
    report: &Report,
    force: bool,
) -> Result<String, (u8, anyhow::Error)> {
    let name = &report.name;
    let Some(latest) = &report.latest else {
        return Err((
            EXIT_UNKNOWN,
            anyhow!("cannot bump {name}: {}", report.errors.join("; ")),
        ));
    };
    let blockers = report
        .findings
        .iter()
        .filter(|(k, _)| *k != Kind::Newer)
        .map(|(_, m)| m.clone());
    let blockers: Vec<_> = blockers
        .chain(report.errors.iter().map(|e| format!("unverified: {e}")))
        .collect();
    if !blockers.is_empty() && !force {
        let list = blockers.join("\n  - ");
        return Err((
            EXIT_CHECK,
            anyhow!("refusing to bump {name} (use --force after investigating):\n  - {list}"),
        ));
    }
    let internal = |e: anyhow::Error| (EXIT_INTERNAL, e);
    let pin = pins
        .get_mut("tools")
        .and_then(|t| t.get_mut(name))
        .and_then(|t| t.get_mut("pinned"));
    *pin.ok_or_else(|| internal(anyhow!("{PIN_FILE} has no pin for {name}")))? = json!(latest);
    let text = serde_json::to_string_pretty(pins).map_err(|e| internal(e.into()))? + "\n";
    fs::write(file, text)
        .with_context(|| format!("cannot write {}", file.display()))
        .map_err(internal)?;
    Ok(format!("{name} pinned at {latest}"))
}

/// Run `cargo xtask upstream`. Returns the exit code.
///
/// # Errors
///
/// Fails when the pin file cannot be read or is malformed.
pub fn run(root: &Path, options: &Options) -> Result<u8> {
    let file = root.join(PIN_FILE);
    let mut pins: Value =
        serde_json::from_str(&read(&file)?).with_context(|| format!("malformed {PIN_FILE}"))?;
    let tools = pins
        .get("tools")
        .and_then(Value::as_object)
        .with_context(|| format!("{PIN_FILE} has no tools"))?;
    if let Some(name) = options.bump.as_ref().filter(|n| !tools.contains_key(*n)) {
        let known = tools.keys().cloned().collect::<Vec<_>>().join(", ");
        eprintln!("unknown tool '{name}'; known: {known}");
        return Ok(EXIT_USAGE);
    }
    let token = github_token();
    let fetch = |url: &str| {
        // The token is for GitHub only; the registries never see it.
        let token = token
            .as_deref()
            .filter(|_| url.starts_with("https://api.github.com/"));
        get(url, token.is_some(), &|u| send(u, token), &|s| {
            thread::sleep(Duration::from_secs(s));
        })
    };
    let probe = |tool: &Value| {
        if options.no_local {
            None
        } else {
            installed(tool)
        }
    };
    let wanted = tools
        .iter()
        .filter(|(name, _)| options.bump.as_ref().is_none_or(|b| b == *name));
    let results: Vec<_> = wanted
        .map(|(name, tool)| check(name, tool, &fetch, &probe))
        .collect();

    if let (Some(_), Some(report)) = (&options.bump, results.first()) {
        return Ok(match bump(&file, &mut pins, report, options.force) {
            Ok(message) => {
                println!("{message}");
                EXIT_OK
            }
            Err((code, e)) => {
                eprintln!("{e:#}");
                code
            }
        });
    }
    let code = exit_code(&results);
    if options.json {
        let list: Vec<_> = results.iter().map(Report::to_json).collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({ "ok": code == EXIT_OK, "results": list }))?
        );
    } else {
        println!("{}", human(&results));
    }
    Ok(if options.strict { code } else { EXIT_OK })
}
