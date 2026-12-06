#[cfg(test)]
#[path = "audit_policy_tests.rs"]
mod tests;
use dx_audit::exception;
use dx_audit::exception::SecurityPolicy;
use dx_audit::exception::SecurityProblem;
use dx_path::workspace;
use std::fs;
use std::io::Error;
use std::io::ErrorKind;

use std::path::Path;

/// The audit today env.
pub const AUDIT_TODAY_ENV: &str = "DX_AUDIT_TODAY";

#[derive(Debug, thiserror::Error)]
/// The policy error.
pub enum PolicyError {
    #[error("could not read {rel}: not valid UTF-8")]
    /// The not utf8.
    NotUtf8 {
        /// Path relative to the root.
        rel: String,
    },
    #[error("could not read {rel}: {error}")]
    /// The read case.
    Read {
        /// The rel.
        rel: String,
        #[source]
        /// The error.
        error: Error,
    },
    #[error(transparent)]
    /// The security invalid case.
    SecurityInvalid(SecurityProblem),
}

/// Implements today utc.
#[inline]
pub fn today_utc(pinned: Option<&str>) -> String {
    pinned
        .filter(|date| {
            date.len() == 10
                && date
                    .bytes()
                    .all(|item| item.is_ascii_digit() || item == b'-')
        })
        .map_or_else(
            || chrono::Utc::now().format("%Y-%m-%d").to_string(),
            str::to_owned,
        )
}

/// Implements read workspace text.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn read_workspace_text(workspace: &Path, rel: &str) -> Result<String, PolicyError> {
    match workspace::resolve_in_workspace(workspace, rel).and_then(fs::read) {
        Err(error) => Err(PolicyError::Read {
            rel: rel.to_owned(),
            error,
        }),
        Ok(bytes) => String::from_utf8(bytes)
            .ok()
            .ok_or_else(|| PolicyError::NotUtf8 {
                rel: rel.to_owned(),
            }),
    }
}

/// Implements read policy text.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn read_policy_text(workspace: &Path, rel: &str) -> Result<Option<String>, PolicyError> {
    match read_workspace_text(workspace, rel) {
        Err(PolicyError::Read { error, rel: _ }) if error.kind() == ErrorKind::NotFound => Ok(None),
        other => other.map(Some),
    }
}

/// Implements load security policy.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn load_security_policy(workspace: &Path) -> Result<SecurityPolicy, PolicyError> {
    let text = read_policy_text(workspace, "security.toml")?;
    exception::load_security(text.as_deref()).map_err(PolicyError::SecurityInvalid)
}
