// Copyright (c) 2026 dummJo / DummVinci. All rights reserved. See LICENSE and NOTICE.
//! Core logic lives here so the CLI stays a thin shell and the logic stays testable.

use thiserror::Error;

/// Errors returned by the core library.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum Error {
    /// The caller passed an empty name.
    #[error("name must not be empty")]
    EmptyName,
}

/// Build a greeting for `name`.
///
/// # Errors
///
/// Returns [`Error::EmptyName`] when `name` is empty or whitespace only.
pub fn greet(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::EmptyName);
    }
    Ok(format!("Hello, {name}!"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greets_trimmed_name() {
        assert_eq!(greet("  Jo ").unwrap(), "Hello, Jo!");
    }

    #[test]
    fn rejects_blank_name() {
        assert_eq!(greet("   "), Err(Error::EmptyName));
    }
}
