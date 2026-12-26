// Copyright (c) 2026 dummJo / DummVinci. MIT licensed, see LICENSE and NOTICE.
//! The program generator. No network and no GitHub: the commands go to a recording fake.
//!
//! The slow end-to-end test needs cached Cargo dependencies and committed work:
//! `cargo test -p xtask --test generate -- --ignored`. Removed from generated programs.
#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

mod common;

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use clap::Parser as _;
use common::{append, copy_checkout, files, re, read, read_at, replace, root, stdout, write};
use tempfile::TempDir;
use xtask::generate::{
    DEFAULT_OWNER, Host, LEGACY_TEMPLATE_NAMES, Options, Outcome, TEMPLATE_NAME, TEMPLATE_ONLY,
    TEMPLATE_REPO, leftovers, rename_tree, run, validate_name,
};
use xtask::util::{canonical, relative};
use xtask::{guard, license};

fn checkout() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let dest = dir.path().join("my-tool");
    copy_checkout(&dest, &[]);
    (dir, dest)
}

fn rename(dest: &Path) -> anyhow::Result<()> {
    rename_tree(dest, "my-tool", DEFAULT_OWNER, TEMPLATE_REPO).map(|_| ())
}

fn renamed() -> (TempDir, PathBuf) {
    let (dir, dest) = checkout();
    rename(&dest).unwrap();
    (dir, dest)
}

#[track_caller]
fn refused(dest: &Path, needles: &[&str]) {
    let error = rename(dest).unwrap_err().to_string();
    for needle in needles {
        assert!(error.contains(needle), "{needle:?} not in {error:?}");
    }
}

#[test]
fn names() {
    for name in ["my-tool", "a", "tool2", "a-b-c"] {
        validate_name(name).unwrap();
    }
    let long = "x".repeat(41);
    let invalid = [
        "",
        "My-Tool",
        "9tool",
        "a--b",
        "-a",
        "a-",
        "a_b",
        "a b",
        "a/b",
        &long,
        "starter",
        "test",
        "xtask",
        TEMPLATE_NAME,
    ];
    for name in invalid.into_iter().chain(LEGACY_TEMPLATE_NAMES) {
        assert!(validate_name(name).is_err(), "{name}");
    }
}

#[test]
fn crates_binary_and_lock_are_renamed() {
    let (_dir, dest) = renamed();
    let read = |rel: &str| read_at(&dest, rel);
    assert!(!dest.join("crates/starter-core").exists());
    let cli = read("crates/my-tool-cli/Cargo.toml");
    for needle in [
        "name = \"my-tool-cli\"",
        "name = \"my-tool\"\npath = \"src/main.rs\"",
        "my-tool-core.workspace = true",
    ] {
        assert!(cli.contains(needle), "{needle}");
    }
    assert!(read("crates/my-tool-core/Cargo.toml").contains("license.workspace = true"));
    assert!(cli.contains("license.workspace = true"));
    let workspace = read("Cargo.toml");
    assert!(workspace.contains("my-tool-core = { path = \"crates/my-tool-core\" }"));
    assert!(workspace.contains(&format!("https://github.com/{DEFAULT_OWNER}/my-tool")));
    assert!(workspace.contains("license = \"MIT\"") && !workspace.contains("license-file"));
    assert!(read("crates/my-tool-cli/src/main.rs").contains("my_tool_core::greet"));
    assert!(read("crates/my-tool-cli/tests/cli.rs").contains("CARGO_BIN_EXE_my-tool"));
    let lock = read("Cargo.lock");
    assert!(lock.contains("name = \"my-tool-core\"") && lock.contains("name = \"my-tool-cli\""));
}

#[test]
fn nothing_about_the_template_is_left() {
    let (_dir, dest) = renamed();
    for rel in TEMPLATE_ONLY {
        assert!(!dest.join(rel).exists(), "{rel}");
    }
    assert!(!dest.join("assets").exists() && !dest.join("docs/site").exists());
    assert_eq!(leftovers(&dest).unwrap(), [""; 0]);
    for path in files(&dest) {
        let (rel, data) = (relative(&dest, &path), fs::read(&path).unwrap());
        assert!(!data.contains(&b'\r'), "{rel} has CR line endings");
        assert!(path.extension().is_none_or(|x| x != "svg"), "{rel}");
        let text = String::from_utf8(data).unwrap();
        assert!(!text.contains("template-only"), "{rel}");
        if !["README.md", "NOTICE"].contains(&rel.as_str()) {
            assert!(!text.to_lowercase().contains(TEMPLATE_NAME), "{rel}");
        }
    }
}

#[test]
fn tooling_is_kept_without_the_generator() {
    let (_dir, dest) = renamed();
    for rel in [
        "xtask/Cargo.toml",
        ".cargo/config.toml",
        "xtask/src/guard.rs",
        "xtask/tests/guard.rs",
        "xtask/src/license.rs",
        "xtask/tests/license.rs",
        "xtask/src/upstream.rs",
        "xtask/tests/upstream.rs",
        "xtask/src/package.rs",
        "xtask/tests/package.rs",
        "upstream.json",
        "rust-guard-allow.toml",
        "docs/LANGUAGE-POLICY.md",
    ] {
        assert!(dest.join(rel).is_file(), "{rel}");
    }
    for rel in ["xtask/src/lib.rs", "xtask/src/main.rs"] {
        assert!(!read_at(&dest, rel).contains("generate"), "{rel}");
    }
    let agent = read_at(&dest, "xtask/src/upstream.rs");
    assert!(agent.contains(&format!(
        "my-tool-upstream-check (https://github.com/{DEFAULT_OWNER}/my-tool)"
    )));
    assert_eq!(guard::problems(&dest), [""; 0]);
    let readme = read_at(&dest, "README.md");
    assert!(
        readme.starts_with("# my-tool\n")
            && readme.contains(&format!(
                "MIT License, see `LICENSE`. {}.",
                license::COPYRIGHT_LINE
            ))
    );
    assert!(readme.contains("cargo xtask guard") && readme.contains("docs/LANGUAGE-POLICY.md"));
}

#[test]
fn license_and_provenance_are_kept() {
    let (_dir, dest) = renamed();
    assert_eq!(read_at(&dest, "LICENSE"), read("LICENSE"));
    assert_eq!(read_at(&dest, "NOTICE"), read("NOTICE"));
    let line = format!("\n{}\n", license::COPYRIGHT_LINE);
    assert!(read_at(&dest, "LICENSE").contains(&line));
    assert_eq!(license::problems(&dest), [""; 0]);
    let header =
        re(r"^// Copyright \(c\) \d{4} \S+ / DummVinci\. MIT licensed, see LICENSE and NOTICE\.\n");
    let sources: Vec<_> = files(&dest)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    assert!(sources.len() >= 3);
    for path in sources {
        assert!(
            header.is_match(&fs::read_to_string(&path).unwrap()),
            "{}",
            path.display()
        );
    }
}

#[test]
fn distribution_guide_loses_its_template_section() {
    let (_dir, dest) = renamed();
    let doc = read_at(&dest, "docs/DISTRIBUTION.md");
    assert!(doc.contains("can still be analyzed and reverse engineered"));
    assert!(!doc.contains("Template button") && !doc.contains("Public repository access"));
}

#[test]
fn links_are_refused() {
    let (dir, dest) = checkout();
    let outside = dir.path().join("notes.txt");
    fs::write(&outside, "keep me").unwrap();
    fs::remove_file(dest.join("README.md")).unwrap();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&outside, dest.join("README.md"));
    #[cfg(not(windows))]
    let linked = std::os::unix::fs::symlink(&outside, dest.join("README.md"));
    if let Err(e) = linked {
        println!("skipped: cannot create symbolic links here: {e}");
        return;
    }
    refused(&dest, &["symbolic link", "README.md"]);
    assert_eq!(fs::read_to_string(outside).unwrap(), "keep me");
}

#[test]
fn slug_of_a_fork_is_replaced_too() {
    let (_dir, dest) = checkout();
    let fork = "acme/forked-template";
    replace(&dest, "Cargo.toml", TEMPLATE_REPO, fork);
    rename_tree(&dest, "from-fork", "acme", fork).unwrap();
    let cargo = read_at(&dest, "Cargo.toml");
    assert!(cargo.contains("https://github.com/acme/from-fork") && !cargo.contains(fork));
}

#[test]
fn every_template_file_exists_and_every_asset_is_listed() {
    for rel in TEMPLATE_ONLY {
        assert!(root().join(rel).is_file(), "{rel}");
    }
    // An unlisted illustration would leak into programs.
    for path in files(&root().join("assets")) {
        let rel = relative(&root(), &path);
        assert!(TEMPLATE_ONLY.contains(&rel.as_str()), "{rel}");
    }
}

#[test]
fn unrelated_files_survive() {
    let (_dir, dest) = checkout();
    let keep = [
        "assets/logo-mine.svg",
        "assets/art/custom.svg",
        "assets/fonts/a.txt",
        "docs/diagram.svg",
        "docs/site/x.txt",
    ];
    for rel in keep {
        write(&dest, rel, "<svg/>\n");
    }
    fs::write(dest.join("docs/latin1.md"), b"caf\xe9").unwrap();
    rename(&dest).unwrap();
    for rel in keep {
        assert_eq!(read_at(&dest, rel), "<svg/>\n", "{rel}");
    }
    assert_eq!(fs::read(dest.join("docs/latin1.md")).unwrap(), b"caf\xe9");
    for rel in TEMPLATE_ONLY {
        assert!(!dest.join(rel).exists(), "{rel}");
    }
}

#[test]
fn template_repository_is_named_consistently() {
    assert_eq!(TEMPLATE_REPO, format!("{DEFAULT_OWNER}/{TEMPLATE_NAME}"));
    assert!(read("Cargo.toml").contains(&format!(
        "repository = \"https://github.com/{TEMPLATE_REPO}\""
    )));
    let agent = format!("{TEMPLATE_NAME}-upstream-check (https://github.com/{TEMPLATE_REPO})");
    assert_eq!(xtask::upstream::USER_AGENT, agent);
    for path in files(&root().join("xtask/tests")) {
        assert!(
            !fs::read_to_string(&path).unwrap().contains(TEMPLATE_REPO),
            "{}",
            path.display()
        );
    }
}

#[test]
fn another_holder_may_be_added_but_the_author_stays() {
    let line = license::COPYRIGHT_LINE;
    let other = line.replace("2026 dummJo", "2027 Contoh Holder Lain");
    let (_dir, dest) = checkout();
    replace(&dest, "LICENSE", line, &format!("{line}\n{other}"));
    rename(&dest).unwrap();
    let (_dir, dest) = checkout();
    replace(&dest, "LICENSE", line, &other);
    refused(&dest, &["license policy violated", line]);
    let (_dir, dest) = checkout();
    replace(
        &dest,
        "Cargo.toml",
        "license = \"MIT\"",
        "license = \"Apache-2.0\"",
    );
    refused(&dest, &["license policy violated", "license = \"MIT\""]);
}

#[test]
fn guard_checks_the_renamed_tree() {
    let (_dir, dest) = checkout();
    write(
        &dest,
        "crates/starter-core/src/native.c",
        "int f(void){return 1;}\n",
    );
    refused(
        &dest,
        &["rust guard failed", "crates/my-tool-core/src/native.c"],
    );
    let (_dir, dest) = checkout();
    append(
        &dest,
        "crates/starter-core/Cargo.toml",
        "\n[build-dependencies]\ncc = \"1\"\n",
    );
    refused(&dest, &["rust guard failed", "depends on `cc`"]);
}

#[test]
fn changed_layouts_and_leftovers_are_refused() {
    let (_dir, dest) = checkout();
    write(&dest, "docs/extra.md", "see the Starter\n");
    refused(
        &dest,
        &["template names left", "docs/extra.md:1: see the Starter"],
    );
    let (_dir, dest) = checkout();
    fs::remove_dir_all(dest.join("crates/starter-cli")).unwrap();
    refused(&dest, &["template layout changed"]);
}

/// Records commands and answers like `git` and `gh` would.
struct Fake {
    dir: TempDir,
    is_template: bool,
    target_exists: bool,
    /// Commands that start like this fail.
    failing: &'static str,
    /// Put a C file into the fresh clone.
    foreign: bool,
    /// What the user types; none when not interactive.
    answer: Option<String>,
    commands: RefCell<Vec<(Vec<String>, Option<PathBuf>)>>,
    said: RefCell<String>,
}

impl Fake {
    fn new() -> Self {
        Self {
            dir: TempDir::new().unwrap(),
            is_template: true,
            target_exists: false,
            failing: "nothing",
            foreign: false,
            answer: None,
            commands: RefCell::default(),
            said: RefCell::default(),
        }
    }

    fn dest(&self) -> PathBuf {
        canonical(self.dir.path()).unwrap().join("my-tool")
    }

    fn main_as(&self, name: &str, args: &[&str]) -> Result<(), String> {
        self.commands.borrow_mut().clear();
        let parent = ["new", name, "--parent", self.dir.path().to_str().unwrap()];
        let options =
            Options::try_parse_from(parent.iter().chain(args)).map_err(|e| e.to_string())?;
        run(&root(), &options, self).map_err(|e| format!("{e:#}"))
    }

    fn main(&self, args: &[&str]) -> Result<(), String> {
        self.main_as("my-tool", args)
    }

    fn commands(&self) -> Vec<String> {
        self.commands
            .borrow()
            .iter()
            .map(|(cmd, _)| cmd.join(" "))
            .collect()
    }

    /// Position of the first command that starts with `prefix`.
    fn at(&self, prefix: &str) -> Option<usize> {
        self.commands().iter().position(|c| c.starts_with(prefix))
    }

    #[track_caller]
    fn ran(&self, prefix: &str) -> String {
        let commands = self.commands();
        commands
            .iter()
            .find(|c| c.starts_with(prefix))
            .unwrap_or_else(|| panic!("no {prefix} in {commands:?}"))
            .clone()
    }
}

impl Host for Fake {
    fn run(&self, cmd: &[&str], cwd: Option<&Path>, _: bool) -> anyhow::Result<Outcome> {
        let line = cmd.join(" ");
        assert!(!line.contains("push"), "{line}");
        self.commands.borrow_mut().push((
            cmd.iter().map(|c| (*c).to_owned()).collect(),
            cwd.map(Path::to_path_buf),
        ));
        let done = |ok, stdout: &str, stderr: &str| {
            Ok(Outcome {
                ok,
                stdout: stdout.into(),
                stderr: stderr.into(),
            })
        };
        if line.starts_with(self.failing) {
            return done(false, "", "boom");
        }
        if line.starts_with("gh repo view") {
            return match (line.contains("isTemplate"), self.target_exists) {
                (true, _) => done(true, &format!("{}\n", self.is_template), ""),
                (_, true) => done(true, "", ""),
                _ => done(false, "", "GraphQL: Could not resolve to a Repository"),
            };
        }
        if line.starts_with("git clone") || line.starts_with("gh repo clone") {
            let dest = Path::new(cmd[cmd.len() - 1]);
            copy_checkout(dest, &[]);
            write(dest, ".git/HEAD", "old history");
            if self.foreign {
                write(dest, "crates/starter-core/src/native.c", "int f;\n");
            }
        }
        done(true, "", "")
    }

    fn has(&self, _: &str) -> bool {
        true
    }

    fn interactive(&self) -> bool {
        self.answer.is_some()
    }

    fn ask(&self, question: &str) -> anyhow::Result<String> {
        self.say(question);
        Ok(self.answer.clone().unwrap_or_default())
    }

    fn pause(&self, _: Duration) {}

    fn say(&self, line: &str) {
        let mut said = self.said.borrow_mut();
        said.push_str(line);
        said.push('\n');
    }
}

#[test]
fn dry_run_shows_the_plan_and_creates_nothing() {
    let fake = Fake::new();
    fake.main(&["--dry-run"]).unwrap();
    let said = fake.said.borrow();
    for needle in [
        "(method: copy)",
        &format!("https://github.com/{TEMPLATE_REPO}.git"),
        "nothing was created",
    ] {
        assert!(said.contains(needle), "{needle:?} not in {said}");
    }
    assert_eq!(fake.commands(), [""; 0]);
    assert!(!fake.dest().exists());
}

#[test]
fn copy_starts_a_new_history_checks_and_commits_without_github() {
    let fake = Fake::new();
    fake.main(&[]).unwrap();
    assert_eq!(fake.at("gh"), None);
    let order = [
        "git clone --no-local --depth 1 --",
        "git init --template=",
        "cargo fmt --all",
        "cargo fmt --all --check",
        "cargo clippy --workspace --all-targets --all-features --locked -- -D warnings",
        "cargo test --workspace --exclude xtask --locked",
        "git add -A",
        "git commit -m Start my-tool",
    ];
    let commands = fake.commands();
    assert_eq!(commands.len(), order.len(), "{commands:?}");
    for (command, start) in commands.iter().zip(order) {
        assert!(command.starts_with(start), "{command}");
    }
    assert!(
        !fake.dest().join(".git").exists(),
        "the source history was kept"
    );
    assert!(fake.dest().join("crates/my-tool-core").is_dir());
}

#[test]
fn local_source_is_cloned_and_checked_offline() {
    let fake = Fake::new();
    fake.main(&["--local-only"]).unwrap();
    assert!(fake.ran("git clone").contains(root().to_str().unwrap()));
    assert!(
        fake.ran("cargo clippy").contains("--offline -- -D")
            && fake.ran("cargo test").ends_with("--offline")
    );
}

#[test]
fn remote_is_attached_after_the_local_commit() {
    let fake = Fake::new();
    fake.main(&["--create-remote", "--yes"]).unwrap();
    let create =
        format!("gh repo create {DEFAULT_OWNER}/my-tool --public --source . --remote origin");
    assert_eq!(fake.ran("gh repo create"), create);
    let at = fake.at("gh repo create").unwrap();
    assert!(fake.at("git commit").unwrap() < at);
    assert_eq!(fake.commands.borrow()[at].1, Some(fake.dest()));
    assert!(!fake.commands().iter().any(|c| c.contains("isTemplate")));
}

#[test]
fn private_visibility() {
    let fake = Fake::new();
    fake.main(&["--create-remote", "--yes", "--private"])
        .unwrap();
    let create = fake.ran("gh repo create");
    assert!(create.contains("--private") && !create.contains("--public"));
}

#[test]
fn template_method_order_and_arguments() {
    let fake = Fake::new();
    fake.main(&["--method", "template", "--create-remote", "--yes"])
        .unwrap();
    let create =
        format!("gh repo create {DEFAULT_OWNER}/my-tool --template {TEMPLATE_REPO} --public");
    assert_eq!(fake.ran("gh repo create"), create);
    let order = [
        "gh repo view",
        "gh repo create",
        "gh repo clone",
        "git add -A",
        "git commit -m",
    ];
    let positions: Vec<_> = order.iter().map(|c| fake.at(c).unwrap()).collect();
    assert!(positions.is_sorted(), "{positions:?}");
    assert!(fake.said.borrow().contains(&create));
}

#[test]
fn template_method_needs_a_template_and_an_explicit_remote() {
    let mut fake = Fake::new();
    assert!(
        fake.main(&["--method", "template", "--yes"])
            .unwrap_err()
            .contains("requires --create-remote")
    );
    assert_eq!(fake.at("gh repo create"), None);
    fake.is_template = false;
    for args in [
        &["--method", "template"][..],
        &["--method", "template", "--dry-run"],
    ] {
        let error = fake.main(args).unwrap_err();
        assert!(
            error.contains("not marked as a template") && error.contains("--method copy"),
            "{error}"
        );
        assert_eq!(fake.at("gh repo create"), None);
    }
}

#[test]
fn conflicting_options_run_nothing() {
    let fake = Fake::new();
    for (args, reason) in [
        (
            &["--local-only", "--method", "template"][..],
            "requires --method copy",
        ),
        (
            &["--local-only", "--create-remote", "--yes"],
            "conflicts with --create-remote",
        ),
        (
            &["--create-remote", "--skip-checks", "--yes"],
            "omit --skip-checks",
        ),
        (&["--owner", "a b"], "--owner"),
    ] {
        let error = fake.main(args).unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert_eq!(fake.commands(), [""; 0]);
    }
    for slug in [TEMPLATE_NAME, "a/b/c", "a b/c", "/x", "x/"] {
        assert!(
            fake.main(&["--template-repo", slug])
                .unwrap_err()
                .contains("--template-repo"),
            "{slug}"
        );
        assert_eq!(fake.commands(), [""; 0]);
    }
    assert!(
        fake.main_as("Bad Name", &["--yes"])
            .unwrap_err()
            .contains("invalid name")
    );
    assert_eq!(fake.commands(), [""; 0]);
}

#[test]
fn target_inside_the_source_is_refused() {
    let fake = Fake::new();
    let options = [
        "new",
        "my-tool",
        "--local-only",
        "--parent",
        root().to_str().unwrap(),
    ]
    .map(str::to_owned);
    let error = run(&root(), &Options::try_parse_from(options).unwrap(), &fake)
        .unwrap_err()
        .to_string();
    assert!(error.contains("outside the source checkout"), "{error}");
    assert_eq!(fake.commands(), [""; 0]);
}

#[test]
fn creating_a_repository_needs_consent() {
    let mut fake = Fake::new();
    assert!(
        fake.main(&["--create-remote"])
            .unwrap_err()
            .contains("--yes")
    );
    fake.answer = Some("nope".into());
    assert!(
        fake.main(&["--create-remote"])
            .unwrap_err()
            .contains("did not match")
    );
    assert_eq!(fake.at("gh repo create"), None);
    fake.answer = Some(format!("{DEFAULT_OWNER}/my-tool\n"));
    fake.main(&["--create-remote"]).unwrap();
    assert!(fake.at("gh repo create").is_some());
}

#[test]
fn existing_repository_blocks_creation() {
    let mut fake = Fake::new();
    fake.target_exists = true;
    assert!(
        fake.main(&["--create-remote", "--yes"])
            .unwrap_err()
            .contains("already exists")
    );
    assert_eq!(fake.at("gh repo create"), None);
}

#[test]
fn failed_checks_mean_no_commit() {
    for failing in ["cargo fmt --all --check", "cargo clippy", "cargo test"] {
        let mut fake = Fake::new();
        fake.failing = failing;
        assert!(
            fake.main(&["--create-remote", "--yes"])
                .unwrap_err()
                .contains(failing)
        );
        assert_eq!(
            (
                fake.at("git add"),
                fake.at("git commit"),
                fake.at("gh repo create")
            ),
            (None, None, None)
        );
    }
}

#[test]
fn failed_guard_means_no_checks_and_no_commit() {
    let mut fake = Fake::new();
    fake.foreign = true;
    let error = fake.main(&["--yes"]).unwrap_err();
    assert!(
        error.contains("rust guard failed") && error.contains("native.c"),
        "{error}"
    );
    assert_eq!(
        (fake.at("cargo"), fake.at("git add"), fake.at("git commit")),
        (None, None, None)
    );
}

#[test]
fn skipped_checks_leave_the_result_uncommitted() {
    let fake = Fake::new();
    fake.main(&["--skip-checks"]).unwrap();
    assert_eq!((fake.at("cargo"), fake.at("git commit")), (None, None));
    assert!(fake.said.borrow().contains("no Cargo checks or commit"));
}

#[test]
fn other_template_repository() {
    for option in ["--template-repo", "--template"] {
        let fake = Fake::new();
        let other = "acme/other-template";
        fake.main(&[
            "--method",
            "template",
            "--create-remote",
            "--yes",
            option,
            other,
        ])
        .unwrap();
        assert!(
            fake.ran("gh repo create")
                .contains(&format!("--template {other} "))
        );
        assert!(fake.ran("gh repo view").contains(other));
    }
}

#[test]
fn existing_folder_is_never_touched() {
    let fake = Fake::new();
    write(&fake.dest(), "notes.txt", "keep me");
    for args in [&["--yes"][..], &["--dry-run"], &["--local-only"]] {
        assert!(fake.main(args).unwrap_err().contains("already exists"));
        assert_eq!(fake.commands(), [""; 0]);
        assert_eq!(fs::read_dir(fake.dest()).unwrap().count(), 1);
        assert_eq!(read_at(&fake.dest(), "notes.txt"), "keep me");
    }
}

/// Output of a command that must succeed. Offline, with a made-up identity.
fn succeed(dir: &Path, target: &Path, cmd: &[&str]) -> String {
    let mut command = Command::new(cmd[0]);
    for role in ["AUTHOR", "COMMITTER"] {
        command.env(format!("GIT_{role}_NAME"), "End to end");
        command.env(
            format!("GIT_{role}_EMAIL"),
            concat!("e2e", "@", "example.invalid"),
        );
    }
    let offline = [
        ("CARGO_NET_OFFLINE", "true"),
        ("GIT_ALLOW_PROTOCOL", "file"),
    ];
    let out = command
        .args(&cmd[1..])
        .current_dir(dir)
        .envs(offline)
        .env("CARGO_TARGET_DIR", target)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{cmd:?}\n{}\n{}",
        stdout(&out),
        common::stderr(&out)
    );
    stdout(&out).trim().to_owned()
}

/// Slow: generate a program from the committed `HEAD`, run all of its own tests, package it and run the result.
#[test]
#[ignore = "slow; needs cached dependencies and committed work"]
fn generated_program_passes_its_own_checks() {
    let dir = TempDir::new().unwrap();
    let base = canonical(dir.path()).unwrap();
    let build = base.join("build");
    let git = |at: &Path, args: &[&str]| succeed(at, &build, &[&["git"], args].concat());
    let source = base.join("source");
    git(
        &base,
        &[
            "clone",
            "--quiet",
            "--no-local",
            root().to_str().unwrap(),
            "source",
        ],
    );
    append(&source, "AGENTS.md", "\nsource-only staged edit\n");
    git(&source, &["add", "AGENTS.md"]);
    append(&source, "AGENTS.md", "source-only unstaged edit\n");
    write(&source, "untracked.txt", "source-only untracked file");
    write(&source, "target/sentinel", "source-only build output");
    let state = || {
        let status = git(&source, &["status", "--porcelain", "--ignored"]);
        (
            status,
            git(&source, &["rev-parse", "HEAD"]),
            git(&source, &["show", ":AGENTS.md"]),
            read_at(&source, "AGENTS.md"),
        )
    };
    let before = state();

    let new = [
        env!("CARGO_BIN_EXE_xtask"),
        "new",
        "e2e-demo",
        "--local-only",
        "--source-dir",
        source.to_str().unwrap(),
        "--parent",
        base.to_str().unwrap(),
    ];
    let log = succeed(&base, &build, &new);
    assert!(!log.contains("$ gh"), "{log}");
    assert_eq!(state(), before);
    let program = base.join("e2e-demo");
    assert_eq!(git(&program, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(git(&program, &["remote"]), "");
    assert_eq!(git(&program, &["status", "--porcelain", "--ignored"]), "");
    assert!(!read_at(&program, "AGENTS.md").contains("source-only"));
    assert!(!program.join("untracked.txt").exists());

    // Everything the new repository's CI runs, now that there is a commit to archive.
    let cargo = |args: &[&str]| succeed(&program, &build, &[&["cargo"], args].concat());
    cargo(&["test", "--workspace", "--all-features", "--locked"]);
    let author = license::COPYRIGHT_LINE;
    let holders = format!(
        "{author}\n{}",
        author.replace("2026 dummJo", "2027 Example Holder")
    );
    replace(&program, "LICENSE", author, &holders);
    cargo(&["xtask", "license"]);
    cargo(&["xtask", "guard"]);
    let out = base.join("release");
    cargo(&["xtask", "package", "--out", out.to_str().unwrap()]);
    let packages: Vec<_> = files(&out)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|x| x == "zip"))
        .collect();
    assert_eq!(packages.len(), 1);
    assert!(relative(&out, &packages[0]).starts_with("e2e-demo-cli-"));
    let extracted = base.join("extracted");
    zip::ZipArchive::new(fs::File::open(&packages[0]).unwrap())
        .unwrap()
        .extract(&extracted)
        .unwrap();
    assert!(read_at(&extracted, "LICENSE").contains(&holders));
    let binary = format!("e2e-demo{}", std::env::consts::EXE_SUFFIX);
    let help = succeed(
        &extracted,
        &build,
        &[extracted.join(&binary).to_str().unwrap(), "--help"],
    );
    assert!(help.contains(&format!("Usage: {binary} <NAME>")), "{help}");
}
