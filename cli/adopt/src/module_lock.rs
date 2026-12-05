use std::fs::read_to_string;
use std::path::Path;

use serde_json::{Value, from_str};

/// Why a lockfile failed the host-independence check.
#[derive(Debug, Eq, PartialEq)]
pub enum LockCheckError {
    /// The lockfile content is not valid or locks per host.
    Invalid(String),
    /// The lockfile could not be read.
    Unreadable(String),
}

/// Fails when a module extension keeps host-specific entries in the lockfile.
///
/// # Errors
/// Returns [`LockCheckError`] when the file is unreadable, not JSON, or has per-host entries.
#[inline]
pub fn check_general_only(path: &Path) -> Result<(), LockCheckError> {
    let shown = path.display();
    let text = read_to_string(path)
        .map_err(|error| LockCheckError::Unreadable(format!("cannot read {shown}: {error}")))?;
    let entries = host_dependent_entries(&text)
        .map_err(|error| LockCheckError::Invalid(format!("{shown} is not JSON: {error}")))?;
    if entries.is_empty() {
        return Ok(());
    }
    Err(LockCheckError::Invalid(format!(
        "{shown} locks {} per host; every module extension must keep one `general` entry, so read the host in a repository rule, not in the extension",
        entries.join(", ")
    )))
}

fn host_dependent_entries(text: &str) -> Result<Vec<String>, serde_json::Error> {
    let lock: Value = from_str(text)?;
    Ok(lock
        .get("moduleExtensions")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .flat_map(|(extension, entries)| {
            entries
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, _)| key)
                .filter(|key| key.as_str() != "general")
                .map(move |key| format!("{extension} ({key})"))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::*;

    #[test]
    fn general_entries_pass() {
        let lock = r#"{"moduleExtensions": {"@@a+//:a.bzl%a": {"general": {}}}, "facts": {}}"#;
        assert_eq!(host_dependent_entries(lock).unwrap(), Vec::<String>::new());
        assert_eq!(host_dependent_entries("{}").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn host_entries_are_named() {
        let lock = r#"{"moduleExtensions": {
            "@@a+//:a.bzl%a": {"general": {}},
            "@@py+//:x.bzl%python": {"os:linux,arch:amd64": {}, "os:osx,arch:aarch64": {}}
        }}"#;
        assert_eq!(
            host_dependent_entries(lock).unwrap(),
            [
                "@@py+//:x.bzl%python (os:linux,arch:amd64)",
                "@@py+//:x.bzl%python (os:osx,arch:aarch64)",
            ]
        );
    }

    #[test]
    fn check_reports_the_extension_and_a_missing_lock() {
        let dir = dx_test_scratch::scratch("dx-adopt-module-lock-").unwrap();
        let path = dir.path().join("MODULE.bazel.lock");
        assert!(matches!(
            check_general_only(&path),
            Err(LockCheckError::Unreadable(_))
        ));
        write(
            &path,
            r#"{"moduleExtensions": {"@@g+//:g.bzl%go_sdk": {"os:windows,arch:amd64": {}}}}"#,
        )
        .unwrap();
        let result = check_general_only(&path);
        assert!(
            matches!(&result, &Err(LockCheckError::Invalid(ref message)) if message.contains("@@g+//:g.bzl%go_sdk (os:windows,arch:amd64)")),
            "{result:?}"
        );
        write(
            &path,
            r#"{"moduleExtensions": {"@@g+//:g.bzl%go_sdk": {"general": {}}}}"#,
        )
        .unwrap();
        assert_eq!(check_general_only(&path), Ok(()));
    }
}
