// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! Generate a program from Ferrule, with a fresh local Git history by default.
//!
//! Copies start from committed files, preserve `LICENSE`, and run the license and language guards plus the Cargo
//! checks before committing. Only `--create-remote` requests a GitHub repository. Nothing is pushed.
//! See `docs/NEW-PROGRAM.md`. This module is removed from the programs it creates.

use std::collections::BTreeMap;
use std::io::{IsTerminal as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;
use std::{fs, io, thread};

use anyhow::{Context, Result, bail, ensure};
use regex::{NoExpand, Regex};

use crate::util::{canonical, literal_regex, relative, walk};
use crate::{guard, license};

/// The one place that names the template repository. Everything else (flags, plan output, name checks, tests) reads it.
pub const TEMPLATE_REPO: &str = "dummJo/ferrule";
/// Owner of the new repository unless `--owner` is given.
pub const DEFAULT_OWNER: &str = "dummJo";
/// Name part of [`TEMPLATE_REPO`].
pub const TEMPLATE_NAME: &str = "ferrule";
/// Former names of the template; still refused as program names.
pub const LEGACY_TEMPLATE_NAMES: [&str; 1] = ["rust-starter"];

/// `<name>-core` must stay a sane crate name.
const MAX_NAME: usize = 40;
const RESERVED: [&str; 13] = [
    "test",
    "core",
    "std",
    "alloc",
    "proc-macro",
    "build",
    "deps",
    "examples",
    "self",
    "super",
    "crate",
    "starter",
    "xtask",
];
/// Directories that are never part of a program's text.
pub const SKIP_DIRS: [&str; 2] = [".git", "target"];
const TEXT_SUFFIXES: [&str; 7] = ["toml", "rs", "md", "lock", "yml", "yaml", "json"];
/// A repository created from a template is populated asynchronously.
const CLONE_ATTEMPTS: u32 = 6;

/// Present in the template only; meaningless in a program repository. Listed by name, not by glob: an unrelated file
/// that a fork keeps in `assets/` must survive generation.
pub const TEMPLATE_ONLY: &[&str] = &[
    "xtask/src/generate.rs",
    "xtask/tests/generate.rs",
    "docs/NEW-PROGRAM.md",
    // Template branding: the logo, its test and the naming rules belong to the template, not to a program built on it.
    "assets/ferrule.svg",
    "xtask/tests/brand.rs",
    "xtask/tests/readme.rs",
    "xtask/tests/authorship.rs",
    "docs/AUTHENTICITY.md",
    "docs/BRANDING.md",
    "docs/site/index.html",
    "assets/art/architecture-dark.svg",
    "assets/art/architecture-light.svg",
    "assets/art/flow-dark.svg",
    "assets/art/flow-light.svg",
    "assets/art/hero-dark.svg",
    "assets/art/hero-light.svg",
    "assets/art/license-dark.svg",
    "assets/art/license-light.svg",
];

static NAME: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$"));
static SLUG: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"^[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9._-]+$"));
/// Text between these markers (markers included) is about the template itself and is cut from the new program.
static SECTION_MD: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(r"(?s)<!-- template-only:start -->.*?<!-- template-only:end -->\n?")
});
static SECTION_CODE: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(
        r"(?ms)^[ \t]*(?://|#) template-only:start$.*?^[ \t]*(?://|#) template-only:end\n?",
    )
});

/// How the new checkout is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Method {
    /// Copy committed files into a fresh history.
    Copy,
    /// Let GitHub create the repository from one marked as a template.
    Template,
}

impl Method {
    fn name(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Template => "template",
        }
    }
}

/// Options of `cargo xtask new`.
#[derive(Debug, clap::Parser)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a command line switch"
)]
pub struct Options {
    /// Repository and program name: lowercase kebab-case, e.g. my-tool.
    name: String,
    /// Owner of the new repository.
    #[arg(long, default_value = DEFAULT_OWNER)]
    owner: String,
    /// Generation method.
    #[arg(long, value_enum, default_value = "copy")]
    method: Method,
    /// GitHub source repository.
    #[arg(long, alias = "template", value_name = "OWNER/REPO", default_value = TEMPLATE_REPO)]
    template_repo: String,
    /// Explicitly request creating a GitHub repository.
    #[arg(long)]
    create_remote: bool,
    /// Use private visibility with --create-remote (default: public).
    #[arg(long)]
    private: bool,
    /// Directory that will contain the new checkout (default: next to this one).
    #[arg(long)]
    parent: Option<PathBuf>,
    /// Print the plan and run read-only checks only.
    #[arg(long)]
    dry_run: bool,
    /// Skip the typed confirmation.
    #[arg(long)]
    yes: bool,
    /// Use a local checkout and offline Cargo checks; no GitHub.
    #[arg(long)]
    local_only: bool,
    /// Clone HEAD of this local checkout.
    #[arg(long, alias = "local-from", value_name = "DIR")]
    source_dir: Option<PathBuf>,
    /// Rename only; no cargo run, no commit.
    #[arg(long)]
    skip_checks: bool,
}

/// Result of a command.
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    /// Whether it exited with 0.
    pub ok: bool,
    /// Standard output, when captured.
    pub stdout: String,
    /// Standard error, when captured.
    pub stderr: String,
}

/// Everything the generator does outside the new checkout, so tests can watch it without running it.
pub trait Host {
    /// Run a command. A non-zero exit is an outcome, not an error.
    ///
    /// # Errors
    ///
    /// Fails when the command cannot be started.
    fn run(&self, cmd: &[&str], cwd: Option<&Path>, capture: bool) -> Result<Outcome>;
    /// Whether `tool` can be started.
    fn has(&self, tool: &str) -> bool;
    /// Whether a person can answer a question.
    fn interactive(&self) -> bool;
    /// Ask a question and return the answer.
    ///
    /// # Errors
    ///
    /// Fails when the answer cannot be read.
    fn ask(&self, question: &str) -> Result<String>;
    /// Wait before trying again.
    fn pause(&self, time: Duration);
    /// Tell the user something.
    fn say(&self, line: &str);
}

/// The real machine.
#[derive(Debug)]
pub struct System;

impl Host for System {
    fn run(&self, cmd: &[&str], cwd: Option<&Path>, capture: bool) -> Result<Outcome> {
        println!("$ {}", cmd.join(" "));
        let (program, args) = cmd.split_first().context("empty command")?;
        let mut command = Command::new(program);
        command.args(args);
        if let Some(dir) = cwd {
            command.current_dir(dir);
        }
        // `cargo xtask` runs this inside cargo; its view of this workspace must not leak into the new one.
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("CARGO_PKG_") || name.starts_with("CARGO_MANIFEST_") {
                command.env_remove(&key);
            }
        }
        let started = || format!("cannot run {program}");
        if capture {
            let out = command
                .stdin(Stdio::null())
                .output()
                .with_context(started)?;
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            return Ok(Outcome {
                ok: out.status.success(),
                stdout: text(&out.stdout),
                stderr: text(&out.stderr),
            });
        }
        Ok(Outcome {
            ok: command.status().with_context(started)?.success(),
            ..Outcome::default()
        })
    }

    fn has(&self, tool: &str) -> bool {
        Command::new(tool)
            .arg("--version")
            .stdin(Stdio::null())
            .output()
            .is_ok()
    }

    fn interactive(&self) -> bool {
        io::stdin().is_terminal()
    }

    fn ask(&self, question: &str) -> Result<String> {
        print!("{question}");
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        Ok(answer)
    }

    fn pause(&self, time: Duration) {
        thread::sleep(time);
    }

    fn say(&self, line: &str) {
        println!("{line}");
    }
}

/// Refuse a name that is not valid for a repository, a crate and a binary alike.
///
/// # Errors
///
/// Fails with the rule the name breaks.
pub fn validate_name(name: &str) -> Result<()> {
    ensure!(
        NAME.is_match(name),
        "invalid name '{name}': use lowercase letters, digits and single hyphens, starting with a letter"
    );
    ensure!(
        name.len() <= MAX_NAME,
        "name is longer than {MAX_NAME} characters"
    );
    let taken =
        RESERVED.contains(&name) || name == TEMPLATE_NAME || LEGACY_TEMPLATE_NAMES.contains(&name);
    ensure!(
        !taken,
        "name '{name}' is reserved or is the template's own name; choose another"
    );
    Ok(())
}

/// Ordered (pattern, replacement) pairs applied to every text file. The slug goes first.
///
/// The template's files carry [`TEMPLATE_REPO`]; `template` is replaced as well, for a fork whose files name the fork.
fn replacements(name: &str, owner: &str, template: &str) -> Result<Vec<(Regex, String)>> {
    let slug = format!("{owner}/{name}");
    [
        (regex::escape(TEMPLATE_REPO), slug.clone()),
        (regex::escape(template), slug),
        (
            format!("{TEMPLATE_NAME}-upstream-check"),
            format!("{name}-upstream-check"),
        ),
        ("starter-core".into(), format!("{name}-core")),
        ("starter-cli".into(), format!("{name}-cli")),
        (
            "starter_core".into(),
            format!("{}_core", name.replace('-', "_")),
        ),
        (
            r"CARGO_BIN_EXE_starter\b".into(),
            format!("CARGO_BIN_EXE_{name}"),
        ),
        (
            r#"(?m)^name = "starter"$"#.into(),
            format!("name = \"{name}\""),
        ),
        (r"\bstarter\(\)".into(), "cli()".into()),
        (
            r"Starter command line\.".into(),
            format!("Command line of {name}."),
        ),
        (
            r"the starter workspace\. Rename and replace\.".into(),
            format!("{name}."),
        ),
    ]
    .into_iter()
    .map(|(pattern, with)| Ok((Regex::new(&pattern)?, with)))
    .collect()
}

fn readme(name: &str, template: &str) -> String {
    format!(
        r#"# {name}

TODO: one sentence on what {name} does.

## Layout

```text
crates/{name}-core   library with the logic (unit tests)
crates/{name}-cli    thin binary `{name}` (integration test against the built binary)
xtask/               repository tooling, run as `cargo xtask`; never shipped
upstream.json        versions the developer tools were last reviewed against
```

## Local checks (same as CI)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo deny check        # cargo install cargo-deny --locked
cargo xtask license
cargo xtask guard
cargo xtask upstream
```

`cargo xtask package` builds, scans and zips a release locally. It publishes nothing.

## Language

The program in `crates/` and the tooling in `xtask/` are Rust. `cargo xtask guard` fails on other-language sources,
build scripts that call compilers, `-sys` dependencies and C bindings (a heuristic, not proof). An exception needs
written approval from the copyright holder and goes into `rust-guard-allow.toml`. See `docs/LANGUAGE-POLICY.md`.

## Notes

- `rust-version` in `Cargo.toml` is the oldest compiler CI checks; raise it only when you need to.
- `panic = "abort"` and `strip` in the release profile make smaller binaries but remove backtraces; change them
  if you need to debug release builds.
- Do not commit prices or rates, personal data of clients, or credentials, even if the repository is private.
- See `docs/TOOLS.md` before using rust-anything or REA, `docs/DISTRIBUTION.md` before publishing a release, and
  `docs/LANGUAGE-POLICY.md` before adding anything that is not Rust.

## License

Proprietary: DummVinci Proprietary License (Written Permission Required), see `LICENSE`. Any use needs prior written
permission from the copyright holder; ask through the contact listed on https://github.com/dummJo, and do not put
confidential data in public issues. A public repository is visible, not open source. Third-party dependencies keep
their own licenses. `cargo xtask license` (also run by the tests) fails if the license drifts to MIT.

Created from `{template}`.
"#
    )
}

/// The files under `root` whose text is renamed.
///
/// # Errors
///
/// Fails when a directory cannot be listed.
pub fn text_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = walk(root, &SKIP_DIRS)?;
    files.retain(|p| {
        p.is_file()
            && p.extension()
                .is_some_and(|x| TEXT_SUFFIXES.iter().any(|s| x == *s))
    });
    Ok(files)
}

/// Lines that still mention the example program in text files, as `path:line: text`.
///
/// `README.md` is skipped: it is generated and credits the template on purpose.
///
/// # Errors
///
/// Fails when a file cannot be read.
pub fn leftovers(root: &Path) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for path in text_files(root)? {
        let rel = relative(root, &path);
        if rel == "README.md" {
            continue;
        }
        let text = String::from_utf8_lossy(&fs::read(&path)?).into_owned();
        for (i, line) in text
            .lines()
            .enumerate()
            .filter(|(_, l)| l.to_lowercase().contains("starter"))
        {
            out.push(format!(
                "{rel}:{}: {}",
                i + 1,
                line.trim().chars().take(100).collect::<String>()
            ));
        }
    }
    Ok(out)
}

/// Remove `rel` and the folders it leaves empty.
fn remove_with_empty_parents(root: &Path, rel: &str) -> Result<()> {
    let file = root.join(rel);
    if file.is_file() {
        fs::remove_file(&file).with_context(|| format!("cannot remove {rel}"))?;
    }
    for folder in file.ancestors().skip(1).take_while(|f| *f != root) {
        if folder.is_dir() && fs::read_dir(folder)?.next().is_none() {
            fs::remove_dir(folder)?;
        }
    }
    Ok(())
}

/// Turn the template checkout `root` into the program `name`. Returns the number of edits per file.
///
/// # Errors
///
/// Fails on a symbolic link, an unexpected layout, a leftover of the template's names, or a guard that refuses the
/// result.
pub fn rename_tree(
    root: &Path,
    name: &str,
    owner: &str,
    template: &str,
) -> Result<BTreeMap<String, usize>> {
    for path in walk(root, &[])? {
        let link = fs::symlink_metadata(&path)?.file_type().is_symlink();
        ensure!(
            !link,
            "cannot rename a checkout containing a symbolic link: {}",
            relative(root, &path)
        );
    }
    for rel in TEMPLATE_ONLY {
        remove_with_empty_parents(root, rel)?;
    }
    let rules = replacements(name, owner, template)?;
    let mut edits = BTreeMap::new();
    for path in text_files(root)? {
        // Not UTF-8: not one of the template's files, so there is nothing of ours to rename in it.
        let Ok(old) = String::from_utf8(fs::read(&path)?) else {
            continue;
        };
        let section = if path.extension().is_some_and(|x| x == "md") {
            &SECTION_MD
        } else {
            &SECTION_CODE
        };
        let mut count = section.find_iter(&old).count();
        let mut new = section.replace_all(&old, "").into_owned();
        for (pattern, with) in &rules {
            count += pattern.find_iter(&new).count();
            new = pattern.replace_all(&new, NoExpand(with)).into_owned();
        }
        if count > 0 {
            fs::write(&path, new)?;
            edits.insert(relative(root, &path), count);
        }
    }
    for part in ["core", "cli"] {
        let old = root.join("crates").join(format!("starter-{part}"));
        ensure!(
            old.is_dir(),
            "template layout changed: crates/starter-{part} not found"
        );
        fs::rename(&old, root.join("crates").join(format!("{name}-{part}")))?;
    }
    fs::write(root.join("README.md"), readme(name, template))?;
    *edits.entry("README.md".into()).or_default() += 1;

    let refuse = |what: &str, found: Vec<String>| {
        ensure!(found.is_empty(), "{what}:\n  {}", found.join("\n  "));
        Ok(())
    };
    refuse("template names left after rename", leftovers(root)?)?;
    refuse(
        "license policy violated after rename",
        license::problems(root),
    )?;
    refuse(
        "rust guard failed after rename (the program must be Rust)",
        guard::problems(root),
    )?;
    Ok(edits)
}

fn preflight(host: &dyn Host, target: Option<&str>, template: Option<&str>) -> Result<()> {
    ensure!(host.has("gh"), "`gh` not found on PATH");
    ensure!(
        host.run(&["gh", "auth", "status"], None, true)?.ok,
        "gh is not logged in: run `gh auth login`"
    );
    if let Some(template) = template {
        let view = [
            "gh",
            "repo",
            "view",
            template,
            "--json",
            "isTemplate",
            "--jq",
            ".isTemplate",
        ];
        let r = host.run(&view, None, true)?;
        ensure!(r.ok, "cannot read template {template}: {}", r.stderr.trim());
        ensure!(
            r.stdout.trim() == "true",
            "{template} is not marked as a template repository; use --method copy (the default)"
        );
    }
    if let Some(target) = target {
        let r = host.run(
            &["gh", "repo", "view", target, "--json", "name"],
            None,
            true,
        )?;
        ensure!(!r.ok, "{target} already exists");
        let absent = r.stderr.contains("Could not resolve to a Repository");
        ensure!(
            absent,
            "cannot tell whether {target} exists: {}",
            r.stderr.trim()
        );
    }
    Ok(())
}

fn confirm(host: &dyn Host, target: &str, visibility: &str) -> Result<()> {
    ensure!(
        host.interactive(),
        "not interactive: pass --yes to confirm creating the repository, or use --dry-run"
    );
    let visibility = visibility.to_uppercase();
    let question = format!(
        "This creates the {visibility} GitHub repository {target}. Type {target} to continue: "
    );
    ensure!(
        host.ask(&question)?.trim() == target,
        "confirmation did not match; nothing was created"
    );
    Ok(())
}

fn clone_created(host: &dyn Host, target: &str, dest: &str) -> Result<()> {
    for attempt in 1..=CLONE_ATTEMPTS {
        if host
            .run(&["gh", "repo", "clone", target, dest], None, true)?
            .ok
        {
            return Ok(());
        }
        if attempt < CLONE_ATTEMPTS {
            host.say(&format!(
                "clone not ready yet (attempt {attempt}/{CLONE_ATTEMPTS}), waiting"
            ));
            host.pause(Duration::from_secs(5));
        }
    }
    bail!("could not clone {target}; the repository exists, clone it by hand and rerun the rename")
}

/// Remove the source history. Git for Windows makes pack files read-only, which can stop a plain removal.
fn remove_history(git: &Path) -> Result<()> {
    if fs::remove_dir_all(git).is_ok() {
        return Ok(());
    }
    #[cfg(windows)]
    for path in walk(git, &[])? {
        let mut permissions = fs::symlink_metadata(&path)?.permissions();
        if permissions.readonly() {
            #[expect(
                clippy::permissions_set_readonly_false,
                reason = "Windows only: clears the read-only attribute"
            )]
            permissions.set_readonly(false);
            fs::set_permissions(&path, permissions)?;
        }
    }
    fs::remove_dir_all(git).with_context(|| format!("cannot remove {}", git.display()))
}

fn copy_source(host: &dyn Host, source: &str, dest: &Path) -> Result<()> {
    let shown = dest.display().to_string();
    let clone = [
        "git",
        "clone",
        "--no-local",
        "--depth",
        "1",
        "--",
        source,
        &shown,
    ];
    ensure!(
        host.run(&clone, None, false)?.ok,
        "could not clone {source}; inspect {shown} before retrying"
    );
    let built = fs::symlink_metadata(dest.join("target")).is_ok();
    ensure!(
        !built,
        "the source commit contains target/; use a source without committed build outputs"
    );
    remove_history(&dest.join(".git"))?;
    let init = host.run(&["git", "init", "--template="], Some(dest), false)?;
    ensure!(init.ok, "could not initialize Git in {shown}");
    Ok(())
}

/// Format, then verify formatting, lints and the program's tests.
///
/// The tooling is linted with the rest, but its tests are left to the new repository's CI: they read the committed
/// `HEAD`, which does not exist yet.
fn run_checks(host: &dyn Host, dest: &Path, offline: bool) -> Result<()> {
    let network: &[&str] = if offline { &["--offline"] } else { &[] };
    let clippy = [
        "cargo",
        "clippy",
        "--workspace",
        "--all-targets",
        "--all-features",
        "--locked",
    ];
    let test = [
        "cargo",
        "test",
        "--workspace",
        "--exclude",
        "xtask",
        "--locked",
    ];
    let steps = [
        // A longer name can change line wrapping; formatting is not logic.
        vec!["cargo", "fmt", "--all"],
        vec!["cargo", "fmt", "--all", "--check"],
        [&clippy[..], network, &["--", "-D", "warnings"]].concat(),
        [&test[..], network].concat(),
    ];
    for step in steps {
        ensure!(
            host.run(&step, Some(dest), false)?.ok,
            "`{}` failed",
            step.join(" ")
        );
    }
    Ok(())
}

/// Resolve a path that need not exist yet.
fn absolute(path: &Path) -> Result<PathBuf> {
    canonical(path)
        .or_else(|_| std::path::absolute(path))
        .with_context(|| format!("bad path {}", path.display()))
}

/// The checked request: what goes where.
struct Request<'a> {
    options: &'a Options,
    target: String,
    dest: PathBuf,
    /// Local checkout to copy, if any.
    local: Option<PathBuf>,
}

impl<'a> Request<'a> {
    fn new(root: &Path, options: &'a Options) -> Result<Self> {
        let Options {
            name,
            owner,
            template_repo,
            ..
        } = options;
        validate_name(name)?;
        ensure!(
            SLUG.is_match(template_repo),
            "invalid --template-repo '{template_repo}': expected OWNER/REPO"
        );
        let target = format!("{owner}/{name}");
        ensure!(
            SLUG.is_match(&target),
            "invalid --owner '{owner}': expected a GitHub owner name"
        );
        let parent = options
            .parent
            .as_deref()
            .or(root.parent())
            .context("the checkout has no parent directory")?;
        let dest = absolute(parent)?.join(name);
        ensure!(
            fs::symlink_metadata(&dest).is_err(),
            "{} already exists",
            dest.display()
        );
        ensure!(
            !(options.local_only && options.create_remote),
            "--local-only conflicts with --create-remote"
        );
        ensure!(
            !(options.create_remote && options.skip_checks),
            "--create-remote requires the Cargo checks; omit --skip-checks"
        );
        let local = match options
            .source_dir
            .as_deref()
            .or(options.local_only.then_some(root))
        {
            None => None,
            Some(source) => {
                ensure!(
                    options.method == Method::Copy,
                    "a local source requires --method copy"
                );
                let source = absolute(source)?;
                let shown = source.display();
                ensure!(
                    !dest.starts_with(&source),
                    "target must be outside the source checkout {shown}; use --parent"
                );
                ensure!(
                    source.join(".git").exists(),
                    "{shown} is not a Git checkout"
                );
                Some(source)
            }
        };
        Ok(Self {
            options,
            target,
            dest,
            local,
        })
    }

    fn uses_template(&self) -> bool {
        self.options.method == Method::Template
    }

    fn visibility(&self) -> &'static str {
        if self.options.private {
            "private"
        } else {
            "public"
        }
    }

    fn source(&self) -> String {
        let remote = || format!("https://github.com/{}.git", self.options.template_repo);
        self.local
            .as_ref()
            .map_or_else(remote, |dir| dir.display().to_string())
    }

    fn create_command(&self) -> Vec<&str> {
        let visibility = if self.options.private {
            "--private"
        } else {
            "--public"
        };
        let mut cmd = vec!["gh", "repo", "create", &self.target];
        if self.uses_template() {
            cmd.extend(["--template", &self.options.template_repo, visibility]);
        } else {
            cmd.extend([visibility, "--source", ".", "--remote", "origin"]);
        }
        cmd
    }

    fn announce(&self, host: &dyn Host) {
        let (method, dest) = (self.options.method.name(), self.dest.display());
        host.say(&format!(
            "Plan for {} (method: {method}) in {dest}",
            self.target
        ));
        if !self.uses_template() {
            let source = self.source();
            host.say(&format!(
                "  clone {source}, keep LICENSE and initialize fresh Git history with no remote"
            ));
        }
        if self.options.create_remote {
            let when = " (after local checks and commit; sets origin without pushing)";
            let when = if self.uses_template() { "" } else { when };
            host.say(&format!("  {}{when}", self.create_command().join(" ")));
        }
        host.say("  rename crates and binary; run license and Rust guards");
        if !self.options.skip_checks {
            host.say("  run fmt, locked clippy and tests, then commit locally; never push");
        }
    }
}

/// Run `cargo xtask new` from the checkout `root`.
///
/// # Errors
///
/// Fails with the first step that did not work. An existing target folder is never changed.
pub fn run(root: &Path, options: &Options, host: &dyn Host) -> Result<()> {
    let request = Request::new(root, options)?;
    let (name, dest) = (&options.name, request.dest.as_path());
    ensure!(host.has("git"), "`git` not found on PATH");
    ensure!(
        options.skip_checks || options.dry_run || host.has("cargo"),
        "`cargo` not found on PATH"
    );
    let from_template = request.uses_template();
    if from_template || options.create_remote {
        let target = options.create_remote.then_some(request.target.as_str());
        preflight(
            host,
            target,
            from_template.then_some(&options.template_repo),
        )?;
    }
    ensure!(
        !from_template || options.create_remote,
        "--method template requires --create-remote; use --method copy for a local repository"
    );
    request.announce(host);
    if options.dry_run {
        host.say("\n--dry-run: nothing was created.");
        return Ok(());
    }
    if options.create_remote && !options.yes {
        confirm(host, &request.target, request.visibility())?;
    }

    // Git clone itself accepts a pre-existing empty directory.
    fs::create_dir_all(dest).with_context(|| format!("cannot create {}", dest.display()))?;
    let shown = dest.display();
    if from_template {
        let created = host.run(&request.create_command(), None, false)?;
        ensure!(
            created.ok,
            "gh repo create failed; the local destination was reserved but not populated"
        );
        clone_created(host, &request.target, &shown.to_string())?;
    } else {
        copy_source(host, &request.source(), dest)?;
    }
    let edits = rename_tree(dest, name, &options.owner, &options.template_repo)?;
    host.say(&format!(
        "renamed: {} edits in {} files",
        edits.values().sum::<usize>(),
        edits.len()
    ));
    if options.skip_checks {
        host.say(&format!(
            "\n--skip-checks: renamed and guards passed; no Cargo checks or commit. Inspect {shown}."
        ));
        return Ok(());
    }
    run_checks(host, dest, request.local.is_some())?;
    let message = format!("Start {name}");
    for step in [
        &["git", "add", "-A"][..],
        &["git", "commit", "-m", &message],
    ] {
        let done = host.run(step, Some(dest), false)?;
        ensure!(
            done.ok,
            "checks passed but the commit failed; review `git -C {shown} status`"
        );
    }
    if options.create_remote && !from_template {
        let created = host.run(&request.create_command(), Some(dest), false)?;
        ensure!(
            created.ok,
            "gh repo create failed; the verified local commit remains in {shown}"
        );
    }
    host.say(&format!(
        "\nOK: {name} renamed, verified and committed locally in {shown}. Nothing was pushed."
    ));
    Ok(())
}
