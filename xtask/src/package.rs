// Copyright (c) 2026 dummJo / DummVinci. MIT licensed, see LICENSE and NOTICE.
//! Build and check a native release package locally. Nothing is published.
//!
//! `dist/release-manifest.toml` lists what may ship and what is scanned for. See `docs/PROTECTION.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::{env, fs, io};

use anyhow::{Context, Result, bail, ensure};
use regex::{Regex, bytes};
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;

use crate::util::{canonical, glob, literal_regex, read, relative, sha256};

/// Options of `cargo xtask package`.
#[derive(Debug, clap::Args)]
pub struct Options {
    /// Cargo workspace (default: this one).
    #[arg(long)]
    root: Option<PathBuf>,
    /// Output directory (default: dist-out in the workspace).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Check an existing native release build.
    #[arg(long)]
    skip_build: bool,
}

/// What may ship and what must not be in it.
#[derive(Debug, Clone)]
pub struct Policy {
    /// Documents to ship, relative to the root.
    pub files: Vec<String>,
    /// Name patterns that are refused even when listed.
    pub denied: Vec<String>,
    /// Patterns that must not occur in any file.
    pub blocked: Vec<Regex>,
    /// Keys of [`Machine`] that must not occur in any file.
    pub machine: Vec<String>,
}

impl Policy {
    /// Parse the text of the release manifest.
    ///
    /// # Errors
    ///
    /// Fails when a list is missing or empty, or a pattern is invalid: an incomplete policy must not pass.
    pub fn parse(text: &str) -> Result<Self> {
        let doc: toml::Table = text.parse().context("malformed release manifest")?;
        let list = |table: &str, key: &str| -> Result<Vec<String>> {
            let values = doc
                .get(table)
                .and_then(|t| t.get(key))
                .and_then(toml::Value::as_array);
            let values =
                values.with_context(|| format!("incomplete release policy: {table}.{key}"))?;
            let strings: Option<Vec<_>> = values
                .iter()
                .map(|v| v.as_str().map(str::to_owned))
                .collect();
            strings
                .filter(|s| !s.is_empty())
                .with_context(|| format!("incomplete release policy: {table}.{key}"))
        };
        let binaries = doc
            .get("allow")
            .and_then(|t| t.get("binaries"))
            .and_then(toml::Value::as_str);
        ensure!(
            binaries == Some("from-cargo-metadata"),
            "incomplete release policy: allow.binaries"
        );
        let machine = list("scan", "machine")?;
        if let Some(key) = machine
            .iter()
            .find(|k| !Machine::KEYS.contains(&k.as_str()))
        {
            bail!("unknown scan.machine key '{key}'");
        }
        Ok(Self {
            files: list("allow", "files")?,
            denied: list("deny", "patterns")?,
            blocked: list("scan", "patterns")?
                .iter()
                .map(|p| Regex::new(p))
                .collect::<Result<_, _>>()?,
            machine,
        })
    }
}

/// Strings that identify the machine a package was built on.
#[derive(Debug, Clone, Default)]
pub struct Machine(pub BTreeMap<&'static str, String>);

impl Machine {
    /// Known keys.
    pub const KEYS: [&'static str; 5] = ["cargo_home", "home", "sysroot", "username", "workspace"];

    fn detect(root: &Path) -> Result<Self> {
        let home = env::home_dir().context("no home directory")?;
        let cargo = env::var_os("CARGO_HOME")
            .filter(|v| !v.is_empty())
            .map_or_else(|| home.join(".cargo"), PathBuf::from);
        let cargo = root.join(cargo);
        let user = ["LOGNAME", "USER", "LNAME", "USERNAME"]
            .iter()
            .find_map(|k| env::var(k).ok().filter(|v| !v.is_empty()));
        let sysroot = output(root, "rustc", &["--print", "sysroot"])?;
        let text = |p: &Path| p.to_string_lossy().into_owned();
        Ok(Self(BTreeMap::from([
            ("home", text(&home)),
            (
                "username",
                user.context("cannot tell the account name, so cannot scan for it")?,
            ),
            ("workspace", text(root)),
            ("cargo_home", text(&canonical(&cargo).unwrap_or(cargo))),
            ("sysroot", sysroot.trim().to_owned()),
        ])))
    }

    /// Occurrences of each string in `data` as UTF-8 and UTF-16LE, ignoring ASCII case and slash direction.
    fn counts(&self, data: &[u8]) -> BTreeMap<&'static str, usize> {
        let fold = |bytes: &[u8]| -> Vec<u8> {
            bytes
                .iter()
                .map(|b| {
                    if *b == b'\\' {
                        b'/'
                    } else {
                        b.to_ascii_lowercase()
                    }
                })
                .collect()
        };
        let folded = fold(data);
        let count = |needle: &[u8]| {
            bytes::Regex::new(&format!("(?-u){}", escape(needle)))
                .map(|r| r.find_iter(&folded).count())
        };
        self.0
            .iter()
            .map(|(key, value)| {
                let wide: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
                let hits =
                    count(&fold(value.as_bytes())).unwrap_or(1) + count(&fold(&wide)).unwrap_or(1);
                (*key, hits)
            })
            .collect()
    }

    /// Cargo environment that maps local paths to neutral ones.
    #[must_use]
    pub fn rustflags(&self, encoded: Option<&str>, plain: Option<&str>) -> String {
        let mut flags: Vec<String> = match encoded {
            Some(flags) => flags
                .split('\x1f')
                .filter(|f| !f.is_empty())
                .map(str::to_owned)
                .collect(),
            None => plain
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        };
        let mut maps: Vec<_> = [
            ("workspace", "/workspace"),
            ("cargo_home", "/cargo"),
            ("sysroot", "/toolchain"),
            ("target", "/target"),
        ]
        .iter()
        .filter_map(|(key, to)| Some((self.0.get(key)?, to)))
        .collect();
        // rustc matches literal prefixes, last match first, so the longest path goes last.
        maps.sort_by_key(|(from, _)| from.len());
        for (from, to) in maps {
            // Both Windows spellings; the set drops the duplicate elsewhere.
            for prefix in BTreeSet::from([from.clone(), from.replace('\\', "/")]) {
                flags.push(format!("--remap-path-prefix={prefix}={to}"));
            }
        }
        flags.join("\x1f")
    }
}

/// `needle` as a byte regex.
fn escape(needle: &[u8]) -> String {
    needle.iter().fold(String::new(), |mut out, byte| {
        // Writing to a String cannot fail.
        let _ = write!(out, r"\x{byte:02x}");
        out
    })
}

/// A release that is about to be packaged.
#[derive(Debug, Clone)]
pub struct Plan {
    /// Canonical workspace root.
    pub root: PathBuf,
    /// Package that owns the binaries.
    pub package: String,
    /// File name of the ZIP.
    pub archive: String,
    /// Binary names and where cargo puts them.
    pub binaries: BTreeMap<String, PathBuf>,
}

impl Plan {
    /// Read the plan from `cargo metadata` output for `host`.
    ///
    /// # Errors
    ///
    /// Fails unless `root` is the workspace and exactly one crate under `crates/` has binaries.
    pub fn from_metadata(root: &Path, metadata: &str, host: &str) -> Result<Self> {
        let meta: Value = serde_json::from_str(metadata).context("malformed cargo metadata")?;
        let text = |v: &Value, key: &str| {
            v.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .with_context(|| format!("cargo metadata has no {key}"))
        };
        ensure!(
            canonical(Path::new(&text(&meta, "workspace_root")?))? == root,
            "--root must name the Cargo workspace"
        );
        let crates = root.join("crates");
        let mut owners = Vec::new();
        for package in meta
            .get("packages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            // Tooling outside `crates/` has a binary too, and must never ship.
            let manifest = PathBuf::from(text(package, "manifest_path")?);
            if !canonical(&manifest)
                .unwrap_or(manifest)
                .starts_with(&crates)
            {
                continue;
            }
            let targets = package
                .get("targets")
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            let is_bin = |t: &&Value| {
                t.get("kind")
                    .and_then(Value::as_array)
                    .is_some_and(|k| k.contains(&json!("bin")))
            };
            let names = targets
                .filter(is_bin)
                .map(|t| text(t, "name"))
                .collect::<Result<Vec<_>>>()?;
            if !names.is_empty() {
                owners.push((text(package, "name")?, text(package, "version")?, names));
            }
        }
        let [(package, version, names)] = owners.as_slice() else {
            bail!(
                "expected one package with binary targets under crates/, found {}",
                owners.len()
            );
        };
        let target = PathBuf::from(text(&meta, "target_directory")?);
        let release = canonical(&target).unwrap_or(target).join("release");
        let suffix = if host.contains("windows") { ".exe" } else { "" };
        Ok(Self {
            root: root.to_path_buf(),
            package: package.clone(),
            archive: format!("{package}-{version}-{host}.zip"),
            binaries: names
                .iter()
                .map(|n| (format!("{n}{suffix}"), release.join(format!("{n}{suffix}"))))
                .collect(),
        })
    }

    fn detect(root: &Path) -> Result<Self> {
        let metadata = output(
            root,
            "cargo",
            &["metadata", "--format-version", "1", "--no-deps", "--locked"],
        )?;
        let version = output(root, "rustc", &["-vV"])?;
        let host = version
            .lines()
            .find_map(|l| l.strip_prefix("host: "))
            .context("rustc names no host")?;
        Self::from_metadata(root, &metadata, host)
    }

    fn build(&self, machine: &Machine) -> Result<()> {
        let var = |name| env::var(name).ok();
        // Build scripts write sources into the target directory, which can be outside of the workspace.
        let mut machine = machine.clone();
        if let Some(target) = self
            .binaries
            .values()
            .find_map(|b| b.parent().and_then(Path::parent))
        {
            machine
                .0
                .insert("target", target.to_string_lossy().into_owned());
        }
        let flags = machine.rustflags(
            var("CARGO_ENCODED_RUSTFLAGS").as_deref(),
            var("RUSTFLAGS").as_deref(),
        );
        let out = Command::new("cargo")
            .args([
                "build",
                "--release",
                "--locked",
                "--package",
                &self.package,
                "--bins",
            ])
            .arg("--message-format=json-render-diagnostics")
            .current_dir(&self.root)
            .env("CARGO_ENCODED_RUSTFLAGS", flags)
            .stderr(Stdio::inherit())
            .output()
            .context("cannot run cargo")?;
        ensure!(out.status.success(), "cargo build failed");
        // Compare with what cargo reports, rather than picking up a stale build.
        let mut built = BTreeSet::new();
        for line in String::from_utf8(out.stdout)?.lines() {
            let message: Value = serde_json::from_str(line).context("malformed cargo message")?;
            if let Some(path) = message.get("executable").and_then(Value::as_str) {
                built.insert(canonical(Path::new(path))?);
            }
        }
        let expected = self
            .binaries
            .values()
            .map(|p| canonical(p))
            .collect::<io::Result<BTreeSet<_>>>()?;
        ensure!(
            built == expected,
            "built executables differ from the expected native release targets"
        );
        Ok(())
    }

    /// Every file that ships, with its source.
    fn sources(&self, policy: &Policy) -> Vec<(String, PathBuf)> {
        let documents = policy.files.iter().map(|n| (n.clone(), self.root.join(n)));
        self.binaries.clone().into_iter().chain(documents).collect()
    }
}

fn output(root: &Path, program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(program)
        .args(args)
        .current_dir(root)
        .stderr(Stdio::inherit())
        .output();
    let out = out.with_context(|| format!("cannot run {program}"))?;
    ensure!(
        out.status.success(),
        "`{program} {}` failed",
        args.join(" ")
    );
    Ok(String::from_utf8(out.stdout)?)
}

/// Whether `pattern` matches the end of `path`, component by component.
fn denied_by(pattern: &str, path: &[&str]) -> bool {
    let pattern: Vec<_> = pattern.split('/').collect();
    path.len() >= pattern.len()
        && pattern
            .iter()
            .zip(&path[path.len() - pattern.len()..])
            .all(|(p, c)| glob(p, c))
}

/// Refuse `names` unless they are safe, not denied and exactly the `allowed` ones.
fn check_names(names: &[&str], allowed: &[&str], denied: &[String]) -> Result<()> {
    static PART: LazyLock<Regex> =
        LazyLock::new(|| literal_regex(r"^[A-Za-z0-9_+.-]*[A-Za-z0-9_+-]$"));
    let folded: BTreeSet<_> = allowed.iter().map(|n| n.to_lowercase()).collect();
    ensure!(folded.len() == allowed.len(), "duplicate package path");
    for name in names {
        ensure!(
            name.split('/').all(|p| PART.is_match(p)),
            "invalid package path: '{name}'"
        );
        let low = name.to_lowercase();
        let parts: Vec<_> = low.split('/').collect();
        let hit =
            |rule: &String| (1..=parts.len()).any(|n| denied_by(&rule.to_lowercase(), &parts[..n]));
        ensure!(!denied.iter().any(hit), "denied package path: {name}");
        ensure!(allowed.contains(name), "outside the allowlist: {name}");
    }
    let present: BTreeSet<_> = names.iter().collect();
    ensure!(
        allowed.iter().all(|a| present.contains(a)),
        "missing package path"
    );
    Ok(())
}

/// Whether `text` uses `user` as an account name rather than as an ordinary word.
fn names_account(text: &str, user: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let Ok(pattern) = Regex::new(&format!("(?i){}", regex::escape(user))) else {
        return true;
    };
    pattern.find_iter(text).any(|m| {
        let (before, after) = (&text[..m.start()], &text[m.end()..]);
        if after.starts_with(['@', '\\', '/']) && !before.ends_with(word) {
            return true;
        }
        if after.starts_with(word) {
            return false;
        }
        let line = before.trim_end_matches([' ', '\t']);
        if line.is_empty() || line.ends_with(['\n', '\\', '/', '@', '=', ':', '\'', '"', '~', '`'])
        {
            return true;
        }
        // "login ubuntu", "by ubuntu": a keyword, then white space, then the name.
        let label = before.trim_end();
        let start = label.rfind(|c: char| !word(c)).map_or(0, |at| at + 1);
        let keywords = ["user", "username", "login", "account", "owner", "by"];
        label.len() < before.len()
            && label
                .get(start..)
                .is_some_and(|l| keywords.contains(&l.to_lowercase().as_str()))
    })
}

/// Remove the identification strings that compilers and linkers leave in a binary.
///
/// A distribution build of GCC writes `GCC: (Ubuntu 13.2.0-23ubuntu4) 13.2.0`. On a machine whose account is `ubuntu`
/// that is not a leak. Only these complete, NUL-terminated strings are ignored, and only for the account name: any
/// other occurrence is still refused, also a bare one that [`names_account`] would not recognize.
fn without_toolchain_idents(data: &[u8]) -> Vec<u8> {
    static IDENT: LazyLock<Option<bytes::Regex>> = LazyLock::new(|| {
        bytes::Regex::new(
            r"(?-u)(?:GCC: \([\w.+~ -]{1,80}\) [0-9]|(?:Ubuntu |Debian )?clang version [0-9]|Linker: (?:Ubuntu |Debian )?LLD [0-9])[\w.+~() -]{0,120}\x00",
        )
        .ok()
    });
    IDENT.as_ref().map_or_else(
        || data.to_vec(),
        |r| r.replace_all(data, &b"\0"[..]).into_owned(),
    )
}

fn wide_text(data: &[u8]) -> String {
    let units: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    String::from_utf16_lossy(&units)
}

/// Refuse a file that holds a blocked pattern or a trace of this machine.
///
/// # Errors
///
/// Fails with the file name and the kind of finding, never with the text that was found.
pub fn scan_file(
    name: &str,
    data: &[u8],
    binary: bool,
    machine: &Machine,
    policy: &Policy,
) -> Result<()> {
    ensure!(binary || !data.contains(&0), "{name}: expected UTF-8 text");
    let mut views = if binary {
        // Embedded wide strings need not start at an even file offset.
        vec![
            wide_text(data),
            wide_text(data.get(1..).unwrap_or_default()),
        ]
    } else {
        Vec::new()
    };
    let text = if binary {
        String::from_utf8_lossy(data).into_owned()
    } else {
        String::from_utf8(data.to_vec()).with_context(|| format!("{name}: expected UTF-8 text"))?
    };
    views.push(text);
    ensure!(
        !views
            .iter()
            .any(|v| policy.blocked.iter().any(|p| p.is_match(v))),
        "{name}: blocked content pattern"
    );
    let counts = machine.counts(data);
    for key in &policy.machine {
        let found = match (key.as_str(), machine.0.get(key.as_str())) {
            ("username", Some(user)) if !binary => views.iter().any(|v| names_account(v, user)),
            ("username", _) => {
                machine
                    .counts(&without_toolchain_idents(data))
                    .get("username")
                    != Some(&0)
            }
            // A missing count means the machine could not be described; refuse rather than guess.
            (key, _) => counts.get(key) != Some(&0),
        };
        ensure!(!found, "{name}: local {key} found");
    }
    Ok(())
}

fn describe_binary(name: &str, source: &Path, data: &[u8], machine: &Machine) {
    static SYMBOL_LIKE: LazyLock<Option<bytes::Regex>> = LazyLock::new(|| {
        bytes::Regex::new(r"(?-u)(?:[A-Za-z_][A-Za-z0-9_]*::)+[A-Za-z_][A-Za-z0-9_]*").ok()
    });
    let siblings: Vec<_> = source
        .parent()
        .and_then(|d| fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    let beside = |ext: &str| {
        siblings
            .iter()
            .filter(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case(OsStr::new(ext)))
            })
            .count()
    };
    let counts: Vec<_> = machine
        .counts(data)
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let symbols = SYMBOL_LIKE
        .as_ref()
        .map_or(0, |r| r.find_iter(data).count());
    println!(
        "{name}: bytes={} {} symbol_like={symbols} .pdb={} .dSYM={} .debug={}",
        data.len(),
        counts.join(" "),
        beside("pdb"),
        beside("dSYM"),
        beside("debug")
    );
}

/// Scan every source and copy it to `stage`. Returns the digest of each scanned file.
///
/// # Errors
///
/// Fails on an unsafe name, a link, a missing file or a finding of [`scan_file`].
pub fn stage_files(
    stage: &Path,
    plan: &Plan,
    machine: &Machine,
    policy: &Policy,
) -> Result<BTreeMap<String, String>> {
    let sources = plan.sources(policy);
    let names: Vec<_> = sources.iter().map(|(n, _)| n.as_str()).collect();
    check_names(&names, &names, &policy.denied)?;
    let mut digests = BTreeMap::new();
    for (name, source) in &sources {
        let real = canonical(source).with_context(|| format!("{name}: cannot read"))?;
        ensure!(
            real == *source && source.is_file(),
            "{name}: expected a regular file without links"
        );
        let data = fs::read(source).with_context(|| format!("{name}: cannot read"))?;
        let binary = plan.binaries.contains_key(name);
        if binary {
            describe_binary(name, source, &data, machine);
        }
        scan_file(name, &data, binary, machine, policy)?;
        digests.insert(name.clone(), sha256(&data));
        let dest = stage.join(name);
        fs::create_dir_all(dest.parent().unwrap_or(stage))?;
        fs::write(dest, data)?;
    }
    Ok(digests)
}

/// Read `stage` back and refuse anything that is not exactly what was scanned.
///
/// # Errors
///
/// Fails on a link, an extra, missing or denied entry, or bytes that changed after the scan.
pub fn checked_payload(
    stage: &Path,
    policy: &Policy,
    digests: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<u8>>> {
    let entries = crate::util::walk(stage, &[])?;
    let mut names = Vec::new();
    for entry in &entries {
        let name = relative(stage, entry);
        let kind = fs::symlink_metadata(entry)?.file_type();
        ensure!(!kind.is_symlink(), "link in staging: {name}");
        if kind.is_file() {
            names.push(name);
        } else {
            let parent = format!("{name}/");
            let expected = kind.is_dir() && digests.keys().any(|n| n.starts_with(&parent));
            ensure!(expected, "unexpected staging entry: {name}");
        }
    }
    let present: Vec<_> = names.iter().map(String::as_str).collect();
    let allowed: Vec<_> = digests.keys().map(String::as_str).collect();
    check_names(&present, &allowed, &policy.denied)?;
    let mut payload = BTreeMap::new();
    for name in names {
        let data = fs::read(stage.join(&name))?;
        ensure!(
            digests.get(&name) == Some(&sha256(&data)),
            "{name}: changed after scanning"
        );
        payload.insert(name, data);
    }
    Ok(payload)
}

/// Write the ZIP, `contents.json` and `SHA256SUMS` to `out`.
///
/// # Errors
///
/// Fails when `out` holds anything but an earlier package of this name, or cannot be written.
pub fn write_package(out: &Path, plan: &Plan, payload: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    fs::create_dir_all(out)?;
    let outputs = ["contents.json", "SHA256SUMS", plan.archive.as_str()];
    for entry in fs::read_dir(out)? {
        let entry = entry?;
        let known = outputs.iter().any(|o| entry.file_name() == *o) && entry.file_type()?.is_file();
        ensure!(known, "unexpected entry in the release output directory");
    }
    let bundle = tempfile::tempdir_in(out)?;
    let mut writer = zip::ZipWriter::new(fs::File::create(bundle.path().join(&plan.archive))?);
    for (name, data) in payload {
        let mode = if plan.binaries.contains_key(name) {
            0o755
        } else {
            0o644
        };
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default())
            .system(zip::System::Unix)
            .unix_permissions(mode);
        writer.start_file(name.as_str(), options)?;
        io::Write::write_all(&mut writer, data)?;
    }
    writer.finish()?.sync_all()?;
    let row = |(name, data): (&String, &Vec<u8>)| json!({ "path": name, "size": data.len(), "sha256": sha256(data) });
    let rows: Vec<_> = payload.iter().map(row).collect();
    fs::write(
        bundle.path().join("contents.json"),
        serde_json::to_string_pretty(&rows)? + "\n",
    )?;
    let mut sums = String::new();
    for name in [plan.archive.as_str(), "contents.json"] {
        writeln!(
            sums,
            "{}  {name}",
            sha256(&fs::read(bundle.path().join(name))?)
        )?;
    }
    fs::write(bundle.path().join("SHA256SUMS"), sums)?;
    for name in outputs {
        fs::rename(bundle.path().join(name), out.join(name))?;
    }
    println!(
        "Wrote {} ({} files), contents.json and SHA256SUMS",
        plan.archive,
        payload.len()
    );
    Ok(())
}

/// Scan, stage and write the package of `plan`. Writes nothing when any check fails.
///
/// # Errors
///
/// Fails with the first check that refuses the package.
pub fn assemble(plan: &Plan, machine: &Machine, policy: &Policy, out: &Path) -> Result<()> {
    let stage = tempfile::tempdir()?;
    let stage = canonical(stage.path()).map(|p| (p, stage))?;
    let digests = stage_files(&stage.0, plan, machine, policy)?;
    let payload = checked_payload(&stage.0, policy, &digests)?;
    write_package(out, plan, &payload)
}

/// Run `cargo xtask package`.
///
/// # Errors
///
/// Fails when the build fails or a check refuses the package.
pub fn run(root: &Path, options: &Options) -> Result<()> {
    let root = canonical(options.root.as_deref().unwrap_or(root))?;
    let policy = Policy::parse(&read(&root.join("dist/release-manifest.toml"))?)?;
    let plan = Plan::detect(&root)?;
    let machine = Machine::detect(&root)?;
    if !options.skip_build {
        plan.build(&machine)?;
    }
    assemble(
        &plan,
        &machine,
        &policy,
        &options.out.clone().unwrap_or_else(|| root.join("dist-out")),
    )
}
