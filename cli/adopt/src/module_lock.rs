//! Checks that `MODULE.bazel.lock` locks each module extension once for every host.

use std::path::Path;

/// Why a `MODULE.bazel.lock` failed [`check_general_only`].
#[derive(Debug, Eq, PartialEq)]
pub enum LockCheckError {
    /// The lock could not be read.
    Unreadable(String),
    /// The lock is not JSON, or an extension has an entry other than `general`.
    Invalid(String),
}

/// Fails when an extension in the lock at `path` has an entry other than `general`.
///
/// Bazel keys an entry by `os:<os>,arch:<arch>` when the extension declared its result
/// host-dependent. Such a lock differs per host, so dx refuses it and names the extensions.
pub fn check_general_only(path: &Path) -> Result<(), LockCheckError> {
    let shown = path.display();
    let text = std::fs::read_to_string(path)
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

/// Lists `<extension> (<key>)` for each extension entry whose key is not `general`.
fn host_dependent_entries(lock: &str) -> Result<Vec<String>, serde_json::Error> {
    let lock: serde_json::Value = serde_json::from_str(lock)?;
    Ok(lock
        .get("moduleExtensions")
        .and_then(serde_json::Value::as_object)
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
        std::fs::write(
            &path,
            r#"{"moduleExtensions": {"@@g+//:g.bzl%go_sdk": {"os:windows,arch:amd64": {}}}}"#,
        )
        .unwrap();
        let result = check_general_only(&path);
        assert!(
            matches!(&result, Err(LockCheckError::Invalid(message)) if message.contains("@@g+//:g.bzl%go_sdk (os:windows,arch:amd64)")),
            "{result:?}"
        );
        std::fs::write(
            &path,
            r#"{"moduleExtensions": {"@@g+//:g.bzl%go_sdk": {"general": {}}}}"#,
        )
        .unwrap();
        assert_eq!(check_general_only(&path), Ok(()));
    }
}
