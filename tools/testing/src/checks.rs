use crate::files::read_lines;
use core::fmt::Debug;
use std::fs;
use std::path::Path;

#[track_caller]
#[inline]
pub fn assert_no_host_compiler(log: &str) {
    assert!(!log.contains("/usr/bin/cc"), "host cc in the log");
    assert!(!log.contains("/usr/bin/gcc"), "host gcc in the log");
}

#[inline]
pub fn assert_valid_json(path: &Path) -> Result<(), String> {
    let text =
        fs::read_to_string(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    serde_json::from_str::<serde_json::Value>(&text)
        .map(|_| ())
        .map_err(|err| format!("{} is not valid JSON: {err}", path.display()))
}

#[must_use]
#[inline]
pub fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[inline]
pub fn expect_absent(path: &Path, patterns: &[&str]) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("missing file {}", path.display()));
    }
    let lines = read_lines(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let mut present = Vec::new();
    for pat in patterns {
        if lines.iter().any(|line| line.contains(pat)) {
            present.push(format!("[{pat}]"));
        }
    }
    if present.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} must not contain:{}",
            path.display(),
            present.join(" ")
        ))
    }
}

#[inline]
pub fn expect_contains(path: &Path, patterns: &[&str]) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("missing file {}", path.display()));
    }
    let lines = read_lines(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let mut missing = Vec::new();
    for pat in patterns {
        if !lines.iter().any(|line| line.contains(pat)) {
            missing.push(format!("[{pat}]"));
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} missing literals:{}",
            path.display(),
            missing.join(" ")
        ))
    }
}

#[must_use]
#[track_caller]
#[inline]
pub fn must<T, E>(result: Result<T, E>, what: &str) -> T
where
    E: Debug,
{
    result.unwrap_or_else(|error| panic!("{what}: {error:?}"))
}

#[inline]
pub fn sha256_file(path: &Path) -> Result<String, String> {
    dx_digest::sha256_file_hex(path).map_err(|error| format!("read {}: {error}", path.display()))
}

#[track_caller]
#[inline]
pub fn starlark_const(text: &str, name: &str, file: &str) -> String {
    let prefix = format!("{name} = \"");
    text.lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("{file} has no {name}"))
        .trim_end_matches('"')
        .to_owned()
}
