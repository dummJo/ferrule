// Copyright (c) 2026 dummJo / DummVinci. MIT licensed, see LICENSE and NOTICE.
//! Command line of the repository tooling.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use xtask::{guard, license, package, upstream, util};

/// Bad command line. Not clap's usual 2, which `upstream --strict` uses for UNKNOWN.
const EXIT_USAGE: u8 = 64;

/// Repository tooling. Not part of the program and never shipped.
#[derive(Debug, Parser)]
#[command(name = "cargo xtask", bin_name = "cargo xtask")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check that the workspace keeps the MIT License and the copyright line.
    License {
        /// Checkout to check (default: this one).
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Check that the program and the tooling are Rust (heuristic, not proof).
    Guard {
        /// Checkout to check (default: this one).
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Check that the tracked developer tools are current and still the same project.
    Upstream(upstream::Options),
    /// Build, scan and zip a native release locally. Nothing is published.
    Package(package::Options),
    // template-only:start
    /// Start a new program repository from this template. Nothing is pushed.
    New(xtask::generate::Options),
    // template-only:end
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse_from(std::env::args_os().collect::<Vec<OsString>>()) {
        Ok(cli) => cli,
        Err(e) => {
            // A closed pipe is the only way printing can fail, and there is nobody left to tell.
            let _ = e.print();
            return if e.use_stderr() {
                ExitCode::from(EXIT_USAGE)
            } else {
                ExitCode::SUCCESS
            };
        }
    };
    let root = match util::workspace_root() {
        Ok(root) => root,
        Err(e) => return fail(&e, 1),
    };
    match cli.command {
        // template-only:start
        Command::New(options) => {
            match xtask::generate::run(&root, &options, &xtask::generate::System) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(&e, 1),
            }
        }
        // template-only:end
        Command::License { root: other } => check(&other.unwrap_or(root), license::report),
        Command::Guard { root: other } => check(&other.unwrap_or(root), guard::report),
        Command::Upstream(options) => match upstream::run(&root, &options) {
            Ok(code) => ExitCode::from(code),
            Err(e) => fail(&e.context("internal error"), upstream::EXIT_INTERNAL),
        },
        Command::Package(options) => match package::run(&root, &options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(&e.context("package refused"), 1),
        },
    }
}

fn fail(error: &anyhow::Error, code: u8) -> ExitCode {
    eprintln!("error: {error:#}");
    ExitCode::from(code)
}

/// Run a policy check: 0 no problem, 1 problems found, 64 when `root` is not a directory.
fn check(root: &std::path::Path, report: fn(&std::path::Path) -> bool) -> ExitCode {
    if !root.is_dir() {
        eprintln!("error: --root {} is not a directory", root.display());
        return ExitCode::from(EXIT_USAGE);
    }
    if report(root) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
