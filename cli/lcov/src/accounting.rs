#[cfg(test)]
#[path = "accounting_tests.rs"]
mod accounting_tests;

use crate::lang::{LineComment, has_suffix, line_comment_syntax};
use crate::{
    FileHits, Ignores, LcovError, find_ignores, is_covered_language, is_ignored, merge_lcov_reports,
};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::DxError;

use dx_path::state::DX_DIR;
/// The sources aspect constant.
pub const SOURCES_ASPECT: &str = "core/quality:coverage_sources.bzl%dx_coverage_sources_aspect";

/// The sources output group constant.
pub const SOURCES_OUTPUT_GROUP: &str = "dx_coverage_sources";
const MANIFEST_VERSION: &str = "v2";

const UNKNOWN_CELL: &str = "unknown";

const DART_ROOT_URI: &str = "org-dartlang-root:///";

const DECLARATION_SUFFIXES: &[&str] = &[".d.ts", ".d.mts", ".d.cts"];

const HEADER_SUFFIXES: &[&str] = &[".h", ".hh", ".hpp", ".hxx"];

#[derive(Debug, Clone, PartialEq, Eq)]
/// The source row type.
pub struct SourceRow {
    /// The generated field.
    pub generated: bool,
    /// The path field.
    pub path: String,
    /// The test field.
    pub test: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The source manifest type.
pub struct SourceManifest {
    /// The cell field.
    pub cell: String,
    /// The rows field.
    pub rows: Vec<SourceRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The disposition type.
pub enum Disposition {
    /// The eligible case.
    Eligible,
    /// The excluded case.
    Excluded,
    /// The support case.
    Support,
    /// The unsupported case.
    Unsupported,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// The cell account type.
pub struct CellAccount {
    /// The absent field.
    pub absent: Vec<String>,
    /// The cell field.
    pub cell: String,
    /// The covered lines field.
    pub covered_lines: u64,
    /// The eligible files field.
    pub eligible_files: u64,
    /// The eligible lines field.
    pub eligible_lines: u64,
    /// The errors field.
    pub errors: Vec<String>,
    /// The excluded files field.
    pub excluded_files: u64,
    /// The excluded lines field.
    pub excluded_lines: u64,
    /// The file lines field.
    pub file_lines: BTreeMap<String, (u64, u64)>,
    /// The files field.
    pub files: BTreeMap<String, Disposition>,
    /// The orphans field.
    pub orphans: Vec<String>,
    /// The raw lines field.
    pub raw_lines: u64,
    /// The support files field.
    pub support_files: u64,
    /// The unsupported files field.
    pub unsupported_files: u64,
}

impl CellAccount {
    #[must_use]
    /// Meets.
    #[inline]
    pub fn meets(&self, minimum: u32) -> bool {
        self.errors.is_empty()
            && self.eligible_lines > 0
            && self.covered_lines * 100 >= u64::from(minimum) * self.eligible_lines
    }

    /// Record orphans.
    #[inline]
    pub fn record_orphans(&mut self, paths: impl IntoIterator<Item = String>) {
        let found: BTreeSet<String> = paths.into_iter().collect();
        for path in found {
            self.errors.push(format!(
                "tracked source not owned by any Bazel target: {path}"
            ));
            self.orphans.push(path);
        }
    }

    #[must_use]
    /// Summary.
    #[inline]
    pub fn summary(&self) -> String {
        format!(
            "coverage sources {}: {} raw, {} excluded, {} eligible, {} covered lines; {} eligible, {} support, {} excluded, {} unsupported files",
            self.cell,
            self.raw_lines,
            self.excluded_lines,
            self.eligible_lines,
            self.covered_lines,
            self.eligible_files,
            self.support_files,
            self.excluded_files,
            self.unsupported_files,
        )
    }
}

#[derive(Debug, Default)]
pub(crate) struct LineCount {
    pub(crate) covered: u64,
    pub(crate) eligible: u64,
    pub(crate) ignored: u64,
    pub(crate) uncovered: Vec<u32>,
}

enum Resolved {
    Dependency,
    Other,
    Path(String),
}

pub(crate) fn count_lines(hits: &FileHits, ignores: &Ignores) -> LineCount {
    let mut count = LineCount::default();
    let mut numbered: Vec<u32> = hits.lines.keys().copied().collect();
    numbered.sort_unstable();
    for line in numbered {
        if is_ignored(ignores, line) {
            count.ignored += 1;
            continue;
        }
        count.eligible += 1;
        if hits.lines.get(&line).is_some_and(|hit| *hit > 0) {
            count.covered += 1;
        } else {
            count.uncovered.push(line);
        }
    }
    count
}

#[must_use]
/// Orphan candidates.
#[inline]
pub fn orphan_candidates(tracked: &[String], ignored_prefixes: &[String]) -> Vec<String> {
    let mut out: Vec<String> = tracked
        .iter()
        .filter(|path| is_covered_language(path))
        .filter(|path| *path != DX_DIR && !path.starts_with(".dx/"))
        .filter(|path| {
            !ignored_prefixes.iter().any(|prefix| {
                let prefix = prefix.trim_start_matches("./").trim_end_matches('/');
                !prefix.is_empty()
                    && (path.as_str() == prefix
                        || path
                            .strip_prefix(prefix)
                            .is_some_and(|rest| rest.starts_with('/')))
            })
        })
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

pub(crate) fn source_key(path: &str) -> String {
    let normalized = normalize_path(path);
    if let Some(rest) = normalized.strip_prefix("bazel-out/")
        && let Some((_, tail)) = rest.split_once("/bin/")
    {
        return tail.to_owned();
    }
    normalized
}

pub(crate) fn resolve_dart_uris(document: &str, owned: &BTreeSet<String>) -> String {
    let mut out = String::with_capacity(document.len());
    let mut dropping = false;
    for line in document.split_inclusive('\n') {
        if let Some(uri) = line.strip_prefix("SF:") {
            match resolve_dart_uri(uri.trim_end(), owned) {
                Resolved::Path(path) => {
                    out.push_str("SF:");
                    out.push_str(&path);
                    out.push('\n');
                    continue;
                }
                Resolved::Dependency => dropping = true,
                Resolved::Other => {}
            }
        }
        if !dropping {
            out.push_str(line);
        } else if line.trim() == "end_of_record" {
            dropping = false;
        }
    }
    out
}
fn resolve_dart_uri(uri: &str, owned: &BTreeSet<String>) -> Resolved {
    if let Some(path) = uri.strip_prefix(DART_ROOT_URI) {
        return Resolved::Path(path.to_owned());
    }
    let Some((_, rest)) = uri
        .strip_prefix("package:")
        .and_then(|rest| rest.split_once('/'))
    else {
        return Resolved::Other;
    };
    let lib = format!("lib/{rest}");
    let suffix = format!("/{lib}");
    let mut found = owned
        .iter()
        .filter(|key| **key == lib || key.ends_with(&suffix));
    match (found.next(), found.next()) {
        (Some(key), None) => Resolved::Path(key.clone()),
        _ => Resolved::Dependency,
    }
}
/// Parse source manifest.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_source_manifest(text: &str) -> Result<SourceManifest, DxError> {
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap_or_default().split(' ').collect();
    let cell = match header.as_slice() {
        &[MANIFEST_VERSION, "cell", cell] if !cell.is_empty() => cell.to_owned(),
        _ => {
            return Err(DxError::failure(format!(
                "unsupported source manifest header: {:?}",
                header.join(" ")
            )));
        }
    };
    if cell == UNKNOWN_CELL {
        return Err(DxError::failure("source manifest names an unknown cell"));
    }
    let mut manifest = SourceManifest {
        cell,
        rows: Vec::new(),
    };
    let mut unpaired: BTreeMap<String, usize> = BTreeMap::new();
    for (index, line) in lines.enumerate() {
        let lineno = index + 2;
        let fields: Vec<&str> = line.splitn(3, ' ').collect();
        let &[kind, origin, path] = fields.as_slice() else {
            return Err(DxError::failure(format!(
                "malformed source manifest row {lineno}: {line:?}"
            )));
        };
        if kind == "cell" {
            return Err(DxError::failure(format!(
                "source manifest names more than one cell at row {lineno}"
            )));
        }
        let test = match kind {
            "prod" => false,
            "test" => true,
            _ => {
                return Err(DxError::failure(format!(
                    "unknown source kind {kind:?} at row {lineno}"
                )));
            }
        };
        let generated = match origin {
            "source" => false,
            "generated" => true,
            _ => {
                return Err(DxError::failure(format!(
                    "unknown source origin {origin:?} at row {lineno}"
                )));
            }
        };
        if path.is_empty() {
            return Err(DxError::failure(format!(
                "malformed source manifest row {lineno}: {line:?}"
            )));
        }
        let row = SourceRow {
            generated,
            path: path.to_owned(),
            test,
        };
        let pair = unpaired
            .get(path)
            .and_then(|&at| manifest.rows.get_mut(at))
            .filter(|held| held.test != test && held.generated == generated);
        if let Some(held) = pair {
            held.test = false;
            let _unused = unpaired.remove(path);
        } else {
            let _unused = unpaired.insert(path.to_owned(), manifest.rows.len());
            manifest.rows.push(row);
        }
    }
    let paths: Vec<&str> = manifest.rows.iter().map(|row| row.path.as_str()).collect();
    let mut errors = Vec::new();
    alias_errors("source manifest", &paths, &mut errors);
    match errors.into_iter().next() {
        Some(error) => Err(DxError::failure(error)),
        None => Ok(manifest),
    }
}

fn is_declaration_stub(path: &str) -> bool {
    DECLARATION_SUFFIXES
        .iter()
        .any(|suffix| has_suffix(path, suffix))
}

fn is_header(path: &str) -> bool {
    HEADER_SUFFIXES
        .iter()
        .any(|suffix| has_suffix(path, suffix))
}

fn read_error(path: &str, error: &LcovError) -> String {
    format!("cannot read {path} for LCOV_EXCL markers: {error}")
}

fn whole_file_excluded(path: &str, source: &str) -> bool {
    let Ok(ignores) = find_ignores(path, source) else {
        return false;
    };
    if ignores.ranges.is_empty() {
        return false;
    }
    let marker = match line_comment_syntax(path) {
        Some(LineComment::Hash) => "#",
        Some(LineComment::Percent) => "%",
        Some(LineComment::DashDash) => "--",
        Some(LineComment::ParenStar) => "(*",
        Some(LineComment::SlashSlash) | None => "//",
    };
    source.lines().zip(1u32..).all(|(line, number)| {
        let text = line.trim();
        text.is_empty() || text.starts_with(marker) || is_ignored(&ignores, number)
    })
}

fn ignore_hygiene_errors(path: &str, hits: &FileHits, ignores: &Ignores) -> Vec<String> {
    let mut errors = Vec::new();
    for line in ignores.singles.keys() {
        if !hits.lines.contains_key(line) {
            errors.push(format!(
                "stale coverage ignore at {path}:{line}: no instrumented line; remove it"
            ));
        }
    }
    for &(start, stop, _) in &ignores.ranges {
        if !hits
            .lines
            .keys()
            .any(|line| start <= *line && *line <= stop)
        {
            errors.push(format!(
                "stale coverage range at {path}:{start}-{stop}: covers no instrumented lines; remove it"
            ));
        }
    }
    if hits.lines.keys().all(|line| is_ignored(ignores, *line)) {
        errors.push(format!(
            "broad coverage ignore at {path}: all {} instrumented lines ignored; narrow the range or reclassify to support",
            hits.lines.len()
        ));
    }
    errors
}

#[must_use]
/// Account.
#[inline]
pub fn account(
    manifests: &[SourceManifest],
    lcov_documents: &[String],
    load_source: &dyn Fn(&str) -> Result<String, LcovError>,
) -> CellAccount {
    let mut result = CellAccount::default();
    let cells: BTreeSet<&str> = manifests
        .iter()
        .map(|module| module.cell.as_str())
        .collect();
    cells
        .iter()
        .next()
        .copied()
        .unwrap_or(UNKNOWN_CELL)
        .clone_into(&mut result.cell);
    if manifests.is_empty() {
        result
            .errors
            .push("no coverage source manifests were reported".to_owned());
    }
    if cells.len() > 1 {
        let names: Vec<&str> = cells.into_iter().collect();
        result.errors.push(format!(
            "coverage source manifests name more than one cell: {}",
            names.join(", ")
        ));
    }
    let owned = owned_sources(manifests);
    let owned_keys: BTreeSet<String> = owned.keys().cloned().collect();
    let resolved: Vec<String> = lcov_documents
        .iter()
        .map(|document| resolve_dart_uris(document, &owned_keys))
        .collect();
    let report = match merge_lcov_reports(&resolved) {
        Ok(report) => report,
        Err(error) => {
            result
                .errors
                .push(format!("invalid coverage report: {error}"));
            BTreeMap::new()
        }
    };
    let reported = reported_hits(report, &owned, &mut result.errors);
    for (key, entry) in &owned {
        let (path, test) = (entry.0.as_str(), entry.1);
        let disposition = if test || is_declaration_stub(path) {
            Disposition::Support
        } else if !is_covered_language(path) {
            Disposition::Unsupported
        } else if let Some(hits) = reported.get(key) {
            if hits.lines.is_empty() {
                Disposition::Support
            } else {
                measure(&mut result, load_source, path, hits)
            }
        } else if whole_file_excluded(path, &load_text(&mut result, load_source, path)) {
            Disposition::Excluded
        } else if is_header(path) {
            Disposition::Support
        } else {
            result.errors.push(format!(
                "production source absent from coverage report: {path}"
            ));
            result.absent.push(path.to_owned());
            continue;
        };
        match disposition {
            Disposition::Eligible => result.eligible_files += 1,
            Disposition::Support => result.support_files += 1,
            Disposition::Excluded => result.excluded_files += 1,
            Disposition::Unsupported => result.unsupported_files += 1,
        }
        let _unused = result.files.insert(path.to_owned(), disposition);
    }
    result
}

fn owned_sources(manifests: &[SourceManifest]) -> BTreeMap<String, (String, bool)> {
    let mut owned: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for row in manifests.iter().flat_map(|module| &module.rows) {
        let slot = owned
            .entry(source_key(&row.path))
            .or_insert_with(|| (row.path.clone(), row.test));
        slot.1 = slot.1 && row.test;
    }
    owned
}

fn reported_hits(
    report: BTreeMap<String, FileHits>,
    owned: &BTreeMap<String, (String, bool)>,
    errors: &mut Vec<String>,
) -> BTreeMap<String, FileHits> {
    let mut reported: BTreeMap<String, FileHits> = BTreeMap::new();
    for (path, hits) in report {
        let key = source_key(&path);
        if !owned.contains_key(&key) {
            errors.push(format!(
                "coverage report path not owned by any target: {path}"
            ));
        }
        reported.entry(key).or_default().merge(hits);
    }
    reported
}

fn measure(
    result: &mut CellAccount,
    load_source: &dyn Fn(&str) -> Result<String, LcovError>,
    path: &str,
    hits: &FileHits,
) -> Disposition {
    let ignores = match load_source(path) {
        Ok(text) => match find_ignores(path, &text) {
            Ok(valid) => valid,
            Err(error) => {
                result.errors.push(error.to_string());
                Ignores::default()
            }
        },
        Err(error) => {
            result.errors.push(read_error(path, &error));
            Ignores::default()
        }
    };
    result
        .errors
        .extend(ignore_hygiene_errors(path, hits, &ignores));
    let count = count_lines(hits, &ignores);
    result.raw_lines += count.eligible + count.ignored;
    result.excluded_lines += count.ignored;
    result.eligible_lines += count.eligible;
    result.covered_lines += count.covered;
    let _unused = result
        .file_lines
        .insert(path.to_owned(), (count.covered, count.eligible));
    Disposition::Eligible
}

fn load_text(
    result: &mut CellAccount,
    load_source: &dyn Fn(&str) -> Result<String, LcovError>,
    path: &str,
) -> String {
    load_source(path).unwrap_or_else(|error| {
        result.errors.push(read_error(path, &error));
        String::new()
    })
}

fn normalize_path(path: &str) -> String {
    let slashed = path.replace('\\', "/");
    let mut rest = slashed.as_str();
    while let Some(stripped) = rest.strip_prefix("./") {
        rest = stripped;
    }
    rest.to_owned()
}

fn alias_errors(label: &str, paths: &[&str], errors: &mut Vec<String>) {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for path in paths {
        let key = normalize_path(path);
        match seen.get(&key) {
            Some(first) if first != path => errors.push(format!(
                "path alias in {label}: {first} and {path} name the same file"
            )),
            Some(_) => errors.push(format!("duplicate path in {label}: {path}")),
            None => {
                let _unused = seen.insert(key, path);
            }
        }
    }
}
