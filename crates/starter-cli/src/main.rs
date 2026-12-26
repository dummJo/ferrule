// Copyright (c) 2026 dummJo / DummVinci. MIT licensed, see LICENSE and NOTICE.
//! Thin command line shell around `starter-core`.

use anyhow::Result;
use clap::Parser;

/// Starter command line.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Name to greet.
    name: String,
}

fn main() -> Result<()> {
    let args = Args::parse();
    println!("{}", starter_core::greet(&args.name)?);
    Ok(())
}
