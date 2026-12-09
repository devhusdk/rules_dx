use alloc::collections::{BTreeMap, BTreeSet};

use crate::accounting::{count_lines, resolve_dart_uris, source_key};
use crate::{
    CellAccount, Disposition, FileHits, Ignores, LcovError, find_ignores, merge_lcov_reports,
};

/// The added lines type.
pub type AddedLines = BTreeMap<String, BTreeSet<u32>>;

#[derive(Debug, Clone, PartialEq, Eq)]
/// The changed line type.
pub struct ChangedLine {
    /// The line field.
    pub line: u32,
    /// The path field.
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The changed account type.
pub struct ChangedAccount {
    /// The covered lines field.
    pub covered_lines: u64,
    /// The eligible lines field.
    pub eligible_lines: u64,
    /// The errors field.
    pub errors: Vec<String>,
    /// The uncovered field.
    pub uncovered: Vec<ChangedLine>,
    /// The uninstrumented field.
    pub uninstrumented: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The changed result type.
pub enum ChangedResult {
    /// The fail case.
    Fail,
    /// The incomplete case.
    Incomplete,
    /// The not applicable case.
    NotApplicable,
    /// The pass case.
    Pass,
}

impl ChangedResult {
    #[must_use]
    /// Name.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::NotApplicable => "not-applicable",
            Self::Incomplete => "incomplete",
        }
    }

    #[must_use]
    /// Ok.
    #[inline]
    pub const fn ok(self) -> bool {
        matches!(self, Self::Pass | Self::NotApplicable)
    }
}

impl ChangedAccount {
    #[must_use]
    /// Result.
    #[inline]
    pub fn result(&self, minimum: u32) -> ChangedResult {
        if !self.uninstrumented.is_empty() {
            ChangedResult::Incomplete
        } else if self.eligible_lines == 0 {
            ChangedResult::NotApplicable
        } else if self.covered_lines * 100 >= u64::from(minimum) * self.eligible_lines {
            ChangedResult::Pass
        } else {
            ChangedResult::Fail
        }
    }
}

fn unquote(raw: &str) -> String {
    let Some(inner) = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return raw.to_owned();
    };
    let mut bytes = Vec::with_capacity(inner.len());
    let mut chars = inner.bytes().peekable();
    while let Some(byte) = chars.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        match chars.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(b'a') => bytes.push(7),
            Some(b'b') => bytes.push(8),
            Some(b'f') => bytes.push(12),
            Some(b'v') => bytes.push(11),
            Some(b'r') => bytes.push(b'\r'),
            Some(digit @ b'0'..=b'7') => {
                let mut value = u32::from(digit - b'0');
                for _ in 0u8..2u8 {
                    let Some(&next @ b'0'..=b'7') = chars.peek() else {
                        break;
                    };
                    value = value * 8 + u32::from(next - b'0');
                    let _unused = chars.next();
                }
                bytes.push(u8::try_from(value & 0xff).unwrap_or_default());
            }
            Some(other) => bytes.push(other),
            None => bytes.push(b'\\'),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn target_path(header: &str) -> Option<String> {
    let raw = header.strip_suffix('\t').unwrap_or(header);
    if raw == "/dev/null" {
        return None;
    }
    let unquoted = unquote(raw);
    let path = unquoted.strip_prefix("b/").unwrap_or(&unquoted);
    Some(source_key(path))
}

fn hunk_range(spec: &str) -> Option<(u32, u32)> {
    let digits = spec.get(1usize..)?;
    match digits.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((digits.parse().ok()?, 1)),
    }
}

#[must_use]
/// Parse added lines.
#[inline]
pub fn parse_added_lines(diff: &str) -> AddedLines {
    let mut added = AddedLines::new();
    let mut current: Option<String> = None;
    let mut old_left = 0u32;
    let mut new_left = 0u32;
    let mut next_line = 0u32;
    for line in diff.lines() {
        if old_left > 0 || new_left > 0 {
            match line.as_bytes().first().copied() {
                Some(b'+') => {
                    if let Some(path) = current.as_ref() {
                        let _unused = added.entry(path.clone()).or_default().insert(next_line);
                    }
                    next_line = next_line.saturating_add(1);
                    new_left = new_left.saturating_sub(1);
                }
                Some(b'-') => old_left = old_left.saturating_sub(1),
                Some(b'\\') => {}
                None | Some(_) => {
                    next_line = next_line.saturating_add(1);
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                }
            }
            continue;
        }
        if line.starts_with("diff --git ") {
            current = None;
        } else if let Some(header) = line.strip_prefix("+++ ") {
            current = target_path(header);
        } else if let Some(header) = line.strip_prefix("@@ ") {
            let mut specs = header.split(' ');
            let old = specs.next().and_then(hunk_range);
            let new = specs.next().and_then(hunk_range);
            if let (Some((_, old_count)), Some((start, new_count))) = (old, new) {
                old_left = old_count;
                new_left = new_count;
                next_line = start;
            }
        }
    }
    added
}

#[must_use]
/// All lines.
#[inline]
pub fn all_lines(text: &str) -> BTreeSet<u32> {
    text.lines().zip(1u32..).map(|(_, number)| number).collect()
}

fn find_key<'input, V>(map: &'input BTreeMap<String, V>, key: &str) -> Option<&'input V> {
    if let Some(value) = map.get(key) {
        return Some(value);
    }
    let lower = key.to_lowercase();
    let mut matches = map
        .iter()
        .filter(|&(candidate, _)| candidate.to_lowercase() == lower);
    match (matches.next(), matches.next()) {
        (Some((_, value)), None) => Some(value),
        _ => None,
    }
}

#[must_use]
/// Changed account.
#[inline]
pub fn changed_account(
    account: &CellAccount,
    lcov_documents: &[String],
    added: &AddedLines,
    load_source: &dyn Fn(&str) -> Result<String, LcovError>,
) -> ChangedAccount {
    let changed: BTreeMap<String, &BTreeSet<u32>> = added
        .iter()
        .map(|(path, lines)| (source_key(path), lines))
        .collect();
    let owned_keys: BTreeSet<String> = account.files.keys().map(|path| source_key(path)).collect();
    let resolved_documents: Vec<String> = lcov_documents
        .iter()
        .map(|document| resolve_dart_uris(document, &owned_keys))
        .collect();
    let mut result = ChangedAccount::default();
    let merged = match merge_lcov_reports(&resolved_documents) {
        Ok(merged) => merged,
        Err(error) => {
            result
                .errors
                .push(format!("invalid coverage report: {error}"));
            BTreeMap::new()
        }
    };
    let mut report: BTreeMap<String, FileHits> = BTreeMap::new();
    for (path, hits) in merged {
        report.entry(source_key(&path)).or_default().merge(hits);
    }
    for (path, disposition) in &account.files {
        if *disposition != Disposition::Eligible {
            continue;
        }
        let key = source_key(path);
        let (Some(lines), Some(hits)) = (find_key(&changed, &key), find_key(&report, &key)) else {
            continue;
        };
        let ignores = match load_source(path) {
            Ok(text) => match find_ignores(path, &text) {
                Ok(valid) => valid,
                Err(error) => {
                    result.errors.push(error.to_string());
                    Ignores::default()
                }
            },
            Err(error) => {
                result
                    .errors
                    .push(format!("cannot read {path} for LCOV_EXCL markers: {error}"));
                Ignores::default()
            }
        };
        let mut touched = FileHits::default();
        for line in *lines {
            if let Some(count) = hits.lines.get(line) {
                let _unused = touched.lines.insert(*line, *count);
            }
        }
        let count = count_lines(&touched, &ignores);
        result.covered_lines += count.covered;
        result.eligible_lines += count.eligible;
        result
            .uncovered
            .extend(count.uncovered.into_iter().map(|line| ChangedLine {
                path: path.clone(),
                line,
            }));
    }
    for path in &account.absent {
        if find_key(&changed, &source_key(path)).is_some() {
            result.uninstrumented.push(path.clone());
        }
    }
    result
}

#[cfg(test)]
#[path = "changed_tests.rs"]
mod changed_tests;
