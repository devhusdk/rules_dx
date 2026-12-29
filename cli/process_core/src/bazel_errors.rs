#[cfg(test)]
#[path = "bazel_errors_tests.rs"]
mod bazel_errors_tests;

pub const DOWNLOAD_DISABLED: &str = "download is disabled";
const MISSING_TARGET: &str = "no such target '";
pub const MISSING_PACKAGE: &str = "no such package '";
pub const LOADING_PACKAGE: &str = "error loading package '";
pub const NO_TARGETS_BENEATH: &str = "no targets found beneath";
const REFERENCED_BY: &str = "referenced by '";
const SKIPPING: &str = "Skipping '";

#[inline]
#[must_use]
pub fn quoted_after<'line>(line: &'line str, marker: &str, end: &str) -> Option<&'line str> {
    line.split_once(marker)
        .and_then(|(_, tail)| tail.split_once(end))
        .map(|(found, _)| found)
        .filter(|found| !found.is_empty())
}

#[inline]
#[must_use]
pub fn missing_target(error: &str) -> Option<&str> {
    quoted_after(error, MISSING_TARGET, "'")
}

#[inline]
#[must_use]
pub fn missing_package(error: &str) -> Option<&str> {
    quoted_after(error, MISSING_PACKAGE, "'")
}

#[inline]
#[must_use]
pub fn loading_package(error: &str) -> Option<&str> {
    quoted_after(error, LOADING_PACKAGE, "'")
}

#[inline]
#[must_use]
pub fn emptied_folder(line: &str) -> Option<&str> {
    let (_, tail) = line.split_once(NO_TARGETS_BENEATH)?;
    tail.strip_prefix(" '")?.split('\'').next()
}

#[inline]
#[must_use]
pub fn missing_repository(error: &str) -> Option<&str> {
    quoted_after(error, "no such package '@@", "//")
}

#[inline]
#[must_use]
pub fn failed_repository(error: &str) -> Option<&str> {
    quoted_after(error, "fetch of repository '", "'")
}

#[inline]
#[must_use]
pub fn referencer(error: &str) -> Option<&str> {
    quoted_after(error, REFERENCED_BY, "'")
}

#[inline]
#[must_use]
pub fn skipped_pattern(error: &str) -> Option<&str> {
    quoted_after(error, SKIPPING, "'")
}

#[inline]
#[must_use]
pub fn asked_missing_target(line: &str) -> Option<&str> {
    let reported = line.strip_prefix("ERROR: ")?;
    let error = reported
        .strip_prefix(SKIPPING)
        .and_then(|rest| rest.split_once("': ").map(|(_, error)| error))
        .unwrap_or(reported);
    (error.starts_with(MISSING_TARGET) && !error.contains(REFERENCED_BY)).then_some(error)
}
