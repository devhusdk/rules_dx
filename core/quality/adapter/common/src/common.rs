//! Helpers shared by the parsers.

use std::path::Path;

use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const DEV_NULL: &str = "/dev/null";

/// A finding with the file it was reported for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFinding {
    /// The reported file.
    pub file: String,
    /// The finding.
    pub finding: Finding,
}

/// A tool report that could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// The analysis was incomplete.
    #[error("{tool} analysis was incomplete: {detail}")]
    Incomplete {
        /// What went wrong.
        detail: String,
        /// The tool id.
        tool: &'static str,
    },
    /// The report is not valid JSON.
    #[error("{tool} output is not the pinned JSON grammar: {detail}")]
    Json {
        /// What went wrong.
        detail: String,
        /// The tool id.
        tool: &'static str,
    },
    /// The report is outside the pinned grammar.
    #[error("{tool} output is outside the pinned grammar: {detail}")]
    Shape {
        /// What went wrong.
        detail: String,
        /// The tool id.
        tool: &'static str,
    },
    /// A file was not among the checked files.
    #[error("{tool} reported an unchecked file: {path}")]
    UnknownFile {
        /// The unchecked path.
        path: String,
        /// The tool id.
        tool: &'static str,
    },
    /// The vale config is unusable.
    #[error("vale needs a usable config: {detail}")]
    ValeConfig {
        /// What went wrong.
        detail: String,
    },
}

impl ParseError {
    /// Shape error for `tool` with `detail`.
    #[inline]
    pub fn shape<Detail>(tool: &'static str, detail: Detail) -> Self
    where
        Detail: Into<String>,
    {
        Self::Shape {
            detail: detail.into(),
            tool,
        }
    }
}

/// Which exit codes a diff tool may use.
#[derive(Debug, Clone, Copy)]
pub enum DiffExit {
    /// Any non-zero exit.
    NonZero,
    /// Exit one.
    One,
    /// Exit zero.
    Zero,
    /// Exit zero or one.
    ZeroOrOne,
}

impl DiffExit {
    fn allows(self, code: Option<i32>) -> bool {
        match self {
            Self::NonZero => code != Some(0),
            Self::One => code == Some(1),
            Self::Zero => code == Some(0),
            Self::ZeroOrOne => code == Some(0) || code == Some(1),
        }
    }
}

/// How listed paths are matched to the checked files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Spelling<'input> {
    /// Paths relative to this directory.
    Below(&'input Path),
    /// Paths spelled exactly as given.
    Exact,
}

/// Whether two Windows paths name the same file, ignoring drive letter case and slash style.
#[must_use]
#[inline]
pub fn same_drive_path(first_path: &str, second_path: &str) -> bool {
    fn drive(path: &str) -> Option<(u8, &str)> {
        match *path.as_bytes() {
            [ref letter, b':', ..] if letter.is_ascii_alphabetic() => path
                .get(2..)
                .map(|rest| (letter.to_ascii_uppercase(), rest)),
            _ => None,
        }
    }
    fn separator(byte: u8) -> u8 {
        if byte == b'\\' { b'/' } else { byte }
    }
    match (drive(first_path), drive(second_path)) {
        (Some((left, a_rest)), Some((right, b_rest))) => {
            left == right
                && a_rest.len() == b_rest.len()
                && a_rest
                    .bytes()
                    .zip(b_rest.bytes())
                    .all(|(x, y)| separator(x) == separator(y))
        }
        (None, None) => first_path == second_path,
        _ => false,
    }
}

/// File in `files` that names the same path as `path`.
///
/// # Errors
///
/// Returns [`ParseError`] when no file in `files` matches `path`.
#[inline]
pub fn known<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    files
        .iter()
        .find(|file| same_drive_path(file, path))
        .copied()
        .ok_or_else(|| ParseError::UnknownFile {
            path: path.to_owned(),
            tool,
        })
}

/// The listed file that `path`, taken relative to `cwd`, names.
///
/// # Errors
///
/// Returns [`ParseError`] when `path` names no listed file.
#[inline]
pub fn known_relative<'input>(
    tool: &'static str,
    files: &[&'input str],
    cwd: &Path,
    path: &str,
) -> Result<&'input str, ParseError> {
    use std::path::{Component, PathBuf};
    let wanted: PathBuf = Path::new(path)
        .components()
        .skip_while(|part| matches!(part, Component::CurDir))
        .collect();
    files
        .iter()
        .copied()
        .find(|file| {
            let candidate = Path::new(file);
            candidate == wanted || candidate.strip_prefix(cwd).is_ok_and(|rest| rest == wanted)
        })
        .ok_or_else(|| ParseError::UnknownFile {
            path: path.to_owned(),
            tool,
        })
}

/// File in `files` whose POSIX spelling equals `path`'s.
///
/// # Errors
///
/// Returns [`ParseError`] when no file in `files` matches `path`.
#[inline]
pub fn known_spelled<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    let wanted = dx_path::posix(Path::new(path));
    files
        .iter()
        .copied()
        .find(|file| dx_path::posix(Path::new(file)) == wanted)
        .ok_or_else(|| ParseError::UnknownFile {
            path: path.to_owned(),
            tool,
        })
}

/// File in `files` matching `path` the way the host spells paths.
///
/// # Errors
///
/// Returns [`ParseError`] when no file in `files` matches `path`.
#[inline]
pub fn known_native<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    if cfg!(windows) {
        known_spelled(tool, files, path)
    } else {
        known(tool, files, path)
    }
}

/// The listed file that `path` names once `.` and `..` parts are resolved lexically.
///
/// # Errors
///
/// Returns [`ParseError`] when `path` escapes its root or names no listed file.
#[inline]
pub fn known_lexical<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    use std::path::{Component, PathBuf};
    let mut clean = PathBuf::new();
    let mut valid = true;
    let plain = dx_path::without_verbatim_str(path);
    for part in Path::new(plain.as_ref()).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => valid &= clean.pop(),
            other @ (Component::Prefix(_) | Component::RootDir | Component::Normal(_)) => {
                clean.push(other.as_os_str());
            }
        }
    }
    files
        .iter()
        .copied()
        .find(|file| valid && Path::new(file) == clean)
        .ok_or_else(|| ParseError::UnknownFile {
            path: path.to_owned(),
            tool,
        })
}

/// Non-empty trimmed lines of `raw`.
///
/// # Errors
///
/// Returns [`ParseError`] when `raw` is not UTF-8.
#[inline]
pub fn lines<'input>(
    tool: &'static str,
    raw: &'input [u8],
) -> Result<Vec<&'input str>, ParseError> {
    Ok(as_text(tool, raw)?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect())
}

/// Known file that prefixes `line`, and the text after its colon.
///
/// # Errors
///
/// Returns [`ParseError`] when `line` does not start with a known file.
#[inline]
pub fn located<'input>(
    tool: &'static str,
    line: &'input str,
    files: &[&'input str],
) -> Result<(&'input str, &'input str), ParseError> {
    if let Some(found) = prefixed(line, files) {
        return Ok(found);
    }
    if !line.contains(':') {
        return Err(missing(tool, "location", line));
    }
    let skip = if dx_path::drive_rooted(line) { 2 } else { 0 };
    let end = line
        .get(skip..)
        .and_then(|tail| tail.find(':'))
        .map_or(line.len(), |at| at + skip);
    Err(ParseError::UnknownFile {
        path: line.get(..end).unwrap_or(line).to_owned(),
        tool,
    })
}

/// Longest file in `files` followed by a colon at the start of `line`.
#[must_use]
#[inline]
pub fn prefixed<'input>(
    line: &'input str,
    files: &[&'input str],
) -> Option<(&'input str, &'input str)> {
    files
        .iter()
        .copied()
        .filter_map(|file| {
            let head = line.get(..file.len())?;
            let same = head == file
                || (cfg!(windows) && dx_path::posix_str(head) == dx_path::posix_str(file));
            if !same {
                return None;
            }
            line.get(file.len()..)?
                .strip_prefix(':')
                .map(|rest| (file, rest))
        })
        .max_by_key(|pair| pair.0.len())
}

/// Row and column from `row<sep>column` text.
#[must_use]
#[inline]
pub fn row_col(text: &str, sep: char) -> Option<(u64, u64)> {
    let (row, col) = text.split_once(sep)?;
    Some((row.trim().parse().ok()?, col.trim().parse().ok()?))
}

/// Path, row and column from `path:row:column` text.
#[must_use]
#[inline]
pub fn path_row_col(text: &str) -> Option<(&str, u64, u64)> {
    let (rest, col) = text.rsplit_once(':')?;
    let (path, row) = rest.rsplit_once(':')?;
    if path.is_empty() {
        return None;
    }
    Some((path, row.trim().parse().ok()?, col.trim().parse().ok()?))
}

/// Line, column and message from `line:column:message` text.
///
/// # Errors
///
/// Returns [`ParseError`] when the line, column or message is missing or malformed.
#[inline]
pub fn columned<'input>(
    tool: &'static str,
    line: &str,
    rest: &'input str,
) -> Result<(u64, u64, &'input str), ParseError> {
    let mut parts = rest.splitn(3, ':');
    let line_no = numbered(tool, "line", line, parts.next())?;
    let column = numbered(tool, "column", line, parts.next())?;
    let tail = parts
        .next()
        .ok_or_else(|| missing(tool, "message", line))?
        .trim();
    Ok((line_no, column, tail))
}

/// The number in `text`, the part of `line` that holds `what`.
///
/// # Errors
///
/// Returns [`ParseError`] when `text` is missing or not a number.
#[inline]
pub fn numbered(
    tool: &'static str,
    what: &str,
    line: &str,
    text: Option<&str>,
) -> Result<u64, ParseError> {
    text.ok_or_else(|| missing(tool, what, line))?
        .trim()
        .parse()
        .map_err(|error| ParseError::shape(tool, format!("malformed {what}: {line}: {error}")))
}

/// Finding with no end, suggestions or related spans.
#[must_use]
#[inline]
pub fn finding(
    tool: &'static str,
    file: &str,
    rule_id: String,
    message: String,
    severity: ToolSeverity,
    start: TextPosition,
    encoding: ColumnEncoding,
) -> FileFinding {
    FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: tool.to_owned(),
            rule_id,
            message,
            severity,
            start,
            end: None,
            suggestions: Vec::new(),
            encoding,
            related: Vec::new(),
        },
    }
}

/// Error when a non-zero exit reported no findings.
///
/// # Errors
///
/// Returns [`ParseError`] when a non-zero exit reported no findings.
#[inline]
pub fn require_findings(
    tool: &'static str,
    findings: &[FileFinding],
    code: Option<i32>,
) -> Result<(), ParseError> {
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::shape(
            tool,
            format!("exit {} with no diagnostics", code_name(code)),
        ));
    }
    Ok(())
}

/// Start position with no end.
#[must_use]
#[inline]
pub fn point(line: u64, column: u64) -> (TextPosition, Option<TextPosition>) {
    (TextPosition { column, line }, None)
}

/// Shape error for a line that lacks `what`.
#[must_use]
#[inline]
pub fn missing(tool: &'static str, what: &str, line: &str) -> ParseError {
    ParseError::shape(tool, format!("malformed {what}: {line}"))
}

/// Exit code as text, or `signal` when there is none.
#[must_use]
#[inline]
pub fn code_name(code: Option<i32>) -> String {
    code.map_or_else(|| "signal".to_owned(), |code| code.to_string())
}

/// Paths of the files a unified diff changes.
#[must_use]
#[inline]
pub fn diff_paths(text: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut index = 0;
    while let Some(current) = lines.get(index).copied() {
        let old = current.strip_prefix("--- ");
        index += 1;
        if let Some((old_count, new_count)) = hunk_counts(current) {
            index = hunk_end(&lines, index, old_count, new_count);
            continue;
        }
        let Some(old_path) = old else {
            continue;
        };
        let new = lines.get(index).and_then(|next| next.strip_prefix("+++ "));
        if new.is_some() {
            index += 1;
        }
        let git = git_prefixed(Some(old_path), new);
        let path = match new {
            Some(new) => diff_path(new, git, false).or_else(|| diff_path(old_path, git, !git)),
            None => diff_path(old_path, git, !git),
        };
        if let Some(path) = path
            && !paths.contains(&path)
        {
            paths.push(path);
        }
    }
    paths
}

/// Old and new line counts from a unified diff hunk header.
#[must_use]
#[inline]
pub fn hunk_counts(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let new = rest.split_once(" @@").map_or(rest, |(new, _)| new);
    Some((range_count(old)?, range_count(new)?))
}

fn range_count(range: &str) -> Option<usize> {
    match range.split_once(',') {
        Some((_, count)) => count.parse().ok(),
        None => Some(1),
    }
}

fn hunk_end(lines: &[&str], mut index: usize, old_count: usize, new_count: usize) -> usize {
    let mut old_seen = 0;
    let mut new_seen = 0;
    while let Some(line) = lines.get(index)
        && (old_seen < old_count || new_seen < new_count)
    {
        match line.as_bytes().first().copied() {
            Some(b' ') => {
                old_seen += 1;
                new_seen += 1;
            }
            Some(b'-') => old_seen += 1,
            Some(b'+') => new_seen += 1,
            Some(b'\\') => {}
            _ => break,
        }
        index += 1;
    }
    index
}
fn git_prefixed(old: Option<&str>, new: Option<&str>) -> bool {
    match (old, new) {
        (Some(old), Some(new)) if new == DEV_NULL => old.starts_with("a/"),
        (Some(old), Some(new)) if old == DEV_NULL => new.starts_with("b/"),
        (Some(old), Some(new)) => old.starts_with("a/") && new.starts_with("b/"),
        _ => false,
    }
}

fn diff_path(raw: &str, git: bool, orig: bool) -> Option<String> {
    let trimmed = raw.split('\t').next().unwrap_or(raw).trim();
    let unprefixed = if git {
        trimmed
            .strip_prefix("a/")
            .or_else(|| trimmed.strip_prefix("b/"))
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
    let unsuffixed = if orig {
        unprefixed.strip_suffix(".orig").unwrap_or(unprefixed)
    } else {
        unprefixed
    };
    if unsuffixed.is_empty() || unsuffixed == DEV_NULL {
        return None;
    }
    Some(unsuffixed.to_owned())
}

fn rubocop_offense(
    tool: &'static str,
    checked: &str,
    off: &serde_json::Value,
) -> Result<FileFinding, ParseError> {
    let line = off
        .get("location")
        .and_then(|line| line.get("line"))
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| ParseError::Shape {
            detail: "missing line".to_owned(),
            tool,
        })?;
    let col = off
        .get("location")
        .and_then(|location| location.get("column"))
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| ParseError::Shape {
            detail: "missing column".to_owned(),
            tool,
        })?;
    let message = off
        .get("message")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_owned();
    if message.is_empty() {
        return Err(ParseError::Shape {
            detail: "missing message".to_owned(),
            tool,
        });
    }
    let rule = off
        .get("cop_name")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_owned();
    let severity = match off.get("severity").and_then(|value| value.as_str()) {
        Some("error" | "fatal") => ToolSeverity::Error,
        Some("warning" | "convention" | "refactor") => ToolSeverity::Warning,
        Some("info") => ToolSeverity::Info,
        other => {
            return Err(ParseError::Shape {
                detail: format!("unknown severity {other:?}"),
                tool,
            });
        }
    };
    if line == 0 || col == 0 {
        return Err(ParseError::Shape {
            detail: "positions must be nonzero".to_owned(),
            tool,
        });
    }
    let (start, end) = point(line, col);
    Ok(FileFinding {
        file: checked.to_owned(),
        finding: Finding {
            tool_id: tool.to_owned(),
            rule_id: rule,
            message,
            severity,
            start,
            end,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    })
}

/// Findings from rubocop-style JSON output.
///
/// # Errors
///
/// Returns [`ParseError`] when a cop crashed or the output does not have the expected shape.
#[inline]
pub fn rubocop_json(
    tool: &'static str,
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    cwd: &Path,
) -> Result<Vec<FileFinding>, ParseError> {
    if let Some(crash) = rubocop_crash(stderr) {
        return Err(ParseError::Shape {
            detail: format!("cop crashed: {crash}"),
            tool,
        });
    }
    let stderr_text = String::from_utf8_lossy(stderr);
    let lines: Vec<String> = stderr_text
        .lines()
        .map(|line| strip_ansi(line).trim().to_owned())
        .collect();
    if !matches!(code, Some(0i32 | 1i32)) {
        let first = lines
            .iter()
            .find(|line| !line.is_empty())
            .map_or("no stderr", String::as_str);
        return Err(ParseError::Shape {
            detail: format!("exit {} : {first}", code_name(code)),
            tool,
        });
    }
    let value: serde_json::Value =
        serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool,
        })?;
    let entries = value
        .get("files")
        .and_then(|array| array.as_array())
        .ok_or_else(|| ParseError::Shape {
            detail: "missing files".to_owned(),
            tool,
        })?;
    let mut findings = Vec::new();
    for entry in entries {
        let path = entry
            .get("path")
            .and_then(|text| text.as_str())
            .ok_or_else(|| ParseError::Shape {
                detail: "missing path".to_owned(),
                tool,
            })?;
        let checked = known_relative(tool, files, cwd, path)?;
        let offenses = entry
            .get("offenses")
            .and_then(|items| items.as_array())
            .ok_or_else(|| ParseError::Shape {
                detail: "missing offenses".to_owned(),
                tool,
            })?;
        for off in offenses {
            findings.push(rubocop_offense(tool, checked, off)?);
        }
    }
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} with no diagnostics", code_name(code)),
            tool,
        });
    }
    Ok(findings)
}

/// Rubocop crash.
#[inline]
#[must_use]
pub fn rubocop_crash(stderr: &[u8]) -> Option<String> {
    let stderr_text = String::from_utf8_lossy(stderr);
    let lines: Vec<String> = stderr_text
        .lines()
        .map(|line| strip_ansi(line).trim().to_owned())
        .collect();
    let inspecting = lines.iter().find(|line| {
        line.contains("An error occurred while ") && line.contains(" cop was inspecting ")
    });
    inspecting
        .or_else(|| lines.iter().find(|line| rubocop_error_summary(line)))
        .cloned()
}

fn rubocop_error_summary(line: &str) -> bool {
    let Some((count, rest)) = line.split_once(' ') else {
        return false;
    };
    !count.is_empty()
        && count.bytes().all(|byte| byte.is_ascii_digit())
        && matches!(rest, "error occurred:" | "errors occurred:")
}

/// One finding per file a formatter's diff output names.
///
/// # Errors
///
/// Returns [`ParseError`] when the exit code does not match the diff, or the diff names an unknown file.
#[inline]
pub fn diff_format(
    tool: &'static str,
    bytes: &[u8],
    code: Option<i32>,
    files: &[&str],
    exit: DiffExit,
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(tool, bytes)?;
    let paths = diff_paths(text);
    if paths.is_empty() {
        if code == Some(0i32) {
            return Ok(Vec::new());
        }
        return Err(ParseError::Shape {
            detail: format!("exit {} with no diff markers", code_name(code)),
            tool,
        });
    }
    if !exit.allows(code) {
        return Err(ParseError::Shape {
            detail: format!("exit {} with diff markers", code_name(code)),
            tool,
        });
    }
    unformatted(tool, files, &paths)
}

/// One finding per file a formatter lists as unformatted.
///
/// # Errors
///
/// Returns [`ParseError`] when a non-zero exit lists no paths, or a listed path is unknown.
#[inline]
pub fn listed_paths(
    tool: &'static str,
    bytes: &[u8],
    code: Option<i32>,
    files: &[&str],
    noise: &[&str],
    spelling: Spelling<'_>,
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(tool, bytes)?;
    let mut paths: Vec<&str> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || noise.contains(&trimmed) {
            continue;
        }
        let path = trimmed.strip_prefix("./").unwrap_or(trimmed);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    if paths.is_empty() {
        if code == Some(0i32) {
            return Ok(Vec::new());
        }
        return Err(ParseError::Shape {
            detail: format!("exit {} with no paths", code_name(code)),
            tool,
        });
    }
    let mut findings = Vec::with_capacity(paths.len());
    for path in paths {
        let checked = match spelling {
            Spelling::Below(cwd) => known_relative(tool, files, cwd, path)?,
            Spelling::Exact => known(tool, files, path)?,
        };
        findings.push(unformatted_at(tool, checked, 1, 1, ColumnEncoding::Scalars));
    }
    Ok(findings)
}

/// Finding when a formatter's output differs from its input.
///
/// # Errors
///
/// Returns [`ParseError`] when the exit is not 0, or the output is empty for a non-empty input.
#[inline]
pub fn rewrite_format(
    tool: &'static str,
    stdout: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
    encoding: ColumnEncoding,
) -> Result<Vec<FileFinding>, ParseError> {
    let _unused = as_text(tool, stdout)?;
    if code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} (want 0)", code_name(code)),
            tool,
        });
    }
    if stdout.is_empty() && !input.is_empty() {
        return Err(ParseError::shape(tool, "no output for a non-empty file"));
    }
    if stdout == input {
        return Ok(Vec::new());
    }
    Ok(vec![unformatted_at(tool, file, 1, 1, encoding)])
}

/// `bytes` as UTF-8 text.
///
/// # Errors
///
/// Returns [`ParseError`] when `bytes` is not UTF-8.
#[inline]
pub fn as_text<'input>(tool: &'static str, bytes: &'input [u8]) -> Result<&'input str, ParseError> {
    core::str::from_utf8(bytes).map_err(|err| ParseError::Shape {
        detail: err.to_string(),
        tool,
    })
}

fn unformatted(
    tool: &'static str,
    files: &[&str],
    paths: &[String],
) -> Result<Vec<FileFinding>, ParseError> {
    paths
        .iter()
        .map(|path| {
            Ok(unformatted_at(
                tool,
                known_native(tool, files, path)?,
                1,
                1,
                ColumnEncoding::Scalars,
            ))
        })
        .collect()
}

/// Unformatted-file finding at `line` and `column`.
#[must_use]
#[inline]
pub fn unformatted_at(
    tool: &'static str,
    file: &str,
    line: u64,
    column: u64,
    encoding: ColumnEncoding,
) -> FileFinding {
    finding(
        tool,
        file,
        String::new(),
        "file is not formatted".to_owned(),
        ToolSeverity::Warning,
        TextPosition { column, line },
        encoding,
    )
}

/// Removes ANSI escape sequences from a line.
#[must_use]
#[inline]
pub fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
            let _unused = chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        FileFinding, ParseError, Spelling, code_name, columned, finding, known, known_native,
        known_relative, lines, located, missing, numbered, path_row_col, prefixed,
        require_findings, row_col,
    };
    use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

    #[test]
    fn lines_drops_blank_lines_and_trims_the_rest() {
        assert_eq!(
            lines("tsc", b"  a.rs:1:1: x  \n\n\t\n b.rs:2:2: y\n").expect("read"),
            vec!["a.rs:1:1: x", "b.rs:2:2: y"]
        );
        let actual = lines("tsc", b"\n \n").expect("read");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(matches!(
            lines("tsc", &[0xff]),
            Err(ParseError::Shape { tool: "tsc", .. })
        ));
    }

    #[test]
    fn a_path_in_host_slashes_names_its_checked_file() {
        let files = ["src/a.js"];
        assert_eq!(known_native("biome", &files, "src/a.js"), Ok("src/a.js"));
        assert_eq!(
            known_native("biome", &files, "src\\a.js").is_ok(),
            cfg!(windows)
        );
        assert!(known_native("biome", &files, "src/b.js").err().is_some());
    }

    #[test]
    fn a_drive_letter_matches_in_either_case() {
        let files = ["D:/w/a.dart"];
        assert_eq!(known("dart", &files, "d:/w/a.dart"), Ok("D:/w/a.dart"));
        assert!(known("dart", &files, "d:/w/b.dart").err().is_some());
        assert!(known("dart", &["/w/a.dart"], "/W/a.dart").err().is_some());
        assert_eq!(
            known("dart", &[r"D:\w\a.dart"], "d:/w/a.dart"),
            Ok(r"D:\w\a.dart")
        );
        assert!(known("dart", &["/w/a"], "/w\\a").err().is_some());
    }

    #[test]
    fn shape_builds_the_shape_variant() {
        assert_eq!(
            ParseError::shape("t", "d"),
            ParseError::Shape {
                detail: "d".to_owned(),
                tool: "t",
            }
        );
    }

    #[test]
    fn row_col_reads_exactly_two_numbers() {
        assert_eq!(row_col("3:7", ':'), Some((3, 7)));
        assert_eq!(row_col(" 3 , 7 ", ','), Some((3, 7)));
        assert_eq!(row_col("3", ':'), None);
        assert_eq!(row_col("a:7", ':'), None);
        assert_eq!(row_col("3:7:", ':'), None);
    }

    #[test]
    fn path_row_col_needs_a_path_line_and_column() {
        assert_eq!(path_row_col("src/a.ex:3:7"), Some(("src/a.ex", 3, 7)));
        assert_eq!(path_row_col(":3:7"), None);
        assert_eq!(path_row_col("src/a.ex:3"), None);
        assert_eq!(path_row_col("src/a.ex"), None);
        assert_eq!(path_row_col(r"C:\a.x:3:7"), Some((r"C:\a.x", 3, 7)));
    }

    #[test]
    fn prefixed_picks_the_longest_checked_file() {
        let files = ["/s/a", "/s/a.b"];
        assert_eq!(prefixed("/s/a.b:1: x", &files), Some(("/s/a.b", "1: x")));
        assert_eq!(prefixed("/s/a:1: x", &files), Some(("/s/a", "1: x")));
        assert_eq!(prefixed("/s/a.bc", &files), None);
        assert_eq!(prefixed("/s/z:1: x", &files), None);
    }

    #[test]
    fn prefixed_reads_backslashes_only_on_windows() {
        let files = ["m/a.py"];
        let found = prefixed(r"m\a.py:1: x", &files);
        if cfg!(windows) {
            assert_eq!(found, Some(("m/a.py", "1: x")));
        } else {
            assert_eq!(found, None);
        }
    }

    #[test]
    fn known_relative_drops_a_leading_current_directory() {
        let cwd = Path::new("/s");
        let files = ["/s/lib/g.cue", "m/a.cue"];
        assert_eq!(
            known_relative("cue", &files, cwd, "./lib/g.cue").expect("known"),
            "/s/lib/g.cue"
        );
        assert_eq!(
            known_relative("cue", &files, cwd, "./m/a.cue").expect("known"),
            "m/a.cue"
        );
        assert!(
            known_relative("cue", &files, cwd, "./lib/h.cue")
                .err()
                .is_some()
        );
    }

    #[test]
    fn located_splits_the_path_and_holds_it_to_the_run() {
        let files = ["/s/a.rs"];
        assert_eq!(
            located("tsc", "/s/a.rs:1:2: x", &files).expect("located"),
            ("/s/a.rs", "1:2: x")
        );
        assert!(matches!(
            located("tsc", "/s/b.rs:1:2: x", &files),
            Err(ParseError::UnknownFile { path, .. }) if path == "/s/b.rs"
        ));
        assert!(
            located("tsc", "no-colon-here", &files)
                .expect_err("no location")
                .to_string()
                .contains("malformed location: no-colon-here")
        );
    }

    #[test]
    fn known_lexical_matches_a_verbatim_spelling_of_a_checked_file() {
        let files = [r"C:\a\b.rs", r"\\h\s\c.rs", "/s/a.rs"];
        for (path, want) in [
            (r"\\?\C:\a\b.rs", r"C:\a\b.rs"),
            (r"\\?\UNC\h\s\c.rs", r"\\h\s\c.rs"),
            ("/s/a.rs", "/s/a.rs"),
        ] {
            assert_eq!(super::known_lexical("t", &files, path), Ok(want), "{path}");
        }
    }

    #[test]
    fn located_reads_colon_in_unix_path() {
        assert_eq!(
            located("tsc", "a:b.sh:1:2: x", &["a:b.sh"]).expect("located"),
            ("a:b.sh", "1:2: x")
        );
    }

    #[test]
    fn located_matches_drive_rooted_paths() {
        let files = [r"C:\a", r"C:\a:b"];
        assert_eq!(
            located("tsc", r"C:\a:b:1:2: x", &files).expect("located"),
            (r"C:\a:b", "1:2: x")
        );
        assert_eq!(
            located("tsc", r"C:\a:1:2: x", &files).expect("located"),
            (r"C:\a", "1:2: x")
        );
        assert!(matches!(
            located("tsc", r"C:\x\b.sh:1:1: m", &files),
            Err(ParseError::UnknownFile { path, .. }) if path == r"C:\x\b.sh"
        ));
        assert!(
            located("tsc", "no-colon-here", &files)
                .expect_err("no location")
                .to_string()
                .contains("malformed location")
        );
    }

    #[test]
    fn columned_splits_the_line_the_column_and_the_tail() {
        assert_eq!(
            columned(
                "tsc",
                "/s/a.rs:3:4: tail: with colons",
                "3:4: tail: with colons"
            )
            .expect("columned"),
            (3, 4, "tail: with colons")
        );
        assert_eq!(
            columned("tsc", "/s/a.rs: 3 :4:x", " 3 :4:x").expect("columned"),
            (3, 4, "x")
        );
        for (rest, field) in [
            ("x:4:tail", "line"),
            ("3:x:tail", "column"),
            ("3:4", "message"),
        ] {
            assert!(
                columned("tsc", "/s/a.rs:3:4:t", rest)
                    .expect_err("malformed")
                    .to_string()
                    .contains(&format!("malformed {field}")),
                "{rest} must fail as a missing {field}"
            );
        }
    }

    #[test]
    fn numbered_names_the_field_it_could_not_read() {
        assert_eq!(
            numbered("tsc", "line", "l", Some(" 12 ")).expect("read"),
            12
        );
        assert_eq!(
            numbered("tsc", "line", "l", Some(""))
                .expect_err("empty")
                .to_string(),
            ParseError::shape(
                "tsc",
                "malformed line: l: cannot parse integer from empty string"
            )
            .to_string()
        );
        assert_eq!(
            numbered("tsc", "line", "l", None)
                .expect_err("absent")
                .to_string(),
            missing("tsc", "line", "l").to_string()
        );
        assert_eq!(
            numbered("tsc", "line", "l", Some("x"))
                .expect_err("text")
                .to_string(),
            ParseError::shape("tsc", "malformed line: l: invalid digit found in string")
                .to_string()
        );
    }

    #[test]
    fn finding_carries_the_tool_the_position_and_nothing_else() {
        let found = finding(
            "tsc",
            "/s/a.rs",
            "R1".to_owned(),
            "msg".to_owned(),
            ToolSeverity::Error,
            TextPosition { line: 3, column: 4 },
            ColumnEncoding::Scalars,
        );
        assert_eq!(found.file, "/s/a.rs");
        assert_eq!(
            found.finding,
            Finding {
                tool_id: "tsc".to_owned(),
                rule_id: "R1".to_owned(),
                message: "msg".to_owned(),
                severity: ToolSeverity::Error,
                start: TextPosition { line: 3, column: 4 },
                end: None,
                suggestions: Vec::new(),
                encoding: ColumnEncoding::Scalars,
                related: Vec::new(),
            }
        );
    }

    #[test]
    fn require_findings_rejects_only_a_silent_non_zero_exit() {
        assert!(require_findings("tsc", &[], Some(0i32)).ok().is_some());
        assert!(require_findings("tsc", &[], None).err().is_some());
        assert!(require_findings("tsc", &[], Some(1i32)).err().is_some());
        let one: Vec<FileFinding> = vec![finding(
            "tsc",
            "/s/a.rs",
            String::new(),
            "m".to_owned(),
            ToolSeverity::Warning,
            TextPosition { line: 1, column: 1 },
            ColumnEncoding::Scalars,
        )];
        assert!(require_findings("tsc", &one, Some(1i32)).ok().is_some());
        assert!(
            require_findings("tsc", &[], Some(2i32))
                .expect_err("silent exit")
                .to_string()
                .contains("exit 2 with no diagnostics")
        );
    }

    #[test]
    fn error_display_is_stable() {
        assert!(
            ParseError::Json {
                detail: "x".to_owned(),
                tool: "vale",
            }
            .to_string()
            .contains("vale")
        );
        assert!(
            ParseError::UnknownFile {
                path: "/s/x".to_owned(),
                tool: "taplo",
            }
            .to_string()
            .contains("/s/x")
        );
        assert!(
            ParseError::ValeConfig {
                detail: "E100".to_owned()
            }
            .to_string()
            .contains("E100")
        );
    }

    #[test]
    fn diff_headers_resolve_every_real_producer_shape() {
        assert_eq!(
            super::diff_paths("--- a/x.go\n+++ b/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["x.go"]
        );
        assert_eq!(
            super::diff_paths(
                "diff x.go.orig x.go\n--- x.go.orig\n+++ x.go\n@@ -1 +1 @@\n-a\n+b\n"
            ),
            ["x.go"]
        );
        assert_eq!(
            super::diff_paths(
                "diff -u x.proto.orig x.proto\n--- x.proto.orig\t2024-01-02 03:04:05.0 +0000\n+++ x.proto\t2024-01-02 03:04:06.0 +0000\n@@ -1 +1 @@\n-a\n+b\n"
            ),
            ["x.proto"]
        );
        assert_eq!(
            super::diff_paths(
                "--- a/q.sql\n+++ b/q.sql\n@@ -1,2 +1,2 @@\n CREATE TABLE t (id int);\n--- drop the old table\n+-- drop the unused table\n"
            ),
            ["q.sql"]
        );
        assert_eq!(
            super::diff_paths(
                "--- a/k.go\n+++ b/k.go\n@@ -5,5 +5,5 @@ import \"fmt\"\n func main() {\n \tfmt.Println(\"a\")\n \tfmt.Println(\"b\")\n--- keep\n+--- other\n }\n"
            ),
            ["k.go"]
        );
        assert_eq!(
            super::diff_paths(
                "--- a/x.go.orig\n+++ x.go\n@@ -1 +1 @@\n-a\n+b\n--- a/y.go.orig\n+++ y.go\n@@ -1 +1 @@\n-c\n+d\n"
            ),
            ["x.go", "y.go"]
        );
        assert_eq!(
            super::diff_paths(
                "--- a/x.go\n+++ b/x.go\n@@ -1,2 +1,2 @@\n-a\n\n+b\n--- a/y.go\n+++ b/y.go\n@@ -1 +1 @@\n-c\n+d\n"
            ),
            ["x.go", "y.go"]
        );
        assert_eq!(
            super::diff_paths("--- a/gone.go\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"),
            ["gone.go"]
        );
        assert_eq!(
            super::diff_paths("--- gone.go.orig\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"),
            ["gone.go"]
        );
        assert_eq!(
            super::diff_paths("--- /dev/null\n+++ b/new.go\n@@ -0,0 +1 @@\n+a\n"),
            ["new.go"]
        );
        let actual = super::diff_paths("--- .orig\n@@ -1 +1 @@\n-a\n+b\n");
        assert!(actual.is_empty(), "{actual:?}");
        assert_eq!(
            super::diff_paths("--- a/.orig\n+++ b/.orig\n@@ -1 +1 @@\n-a\n+b\n"),
            [".orig"]
        );
    }

    #[test]
    fn diff_headers_keep_a_file_whose_own_name_ends_in_orig() {
        assert_eq!(
            super::diff_paths("--- a/patch.orig\n+++ b/patch.orig\n@@ -1 +1 @@\n-a\n+b\n"),
            ["patch.orig"]
        );
        assert_eq!(
            super::diff_paths("--- a/patch.orig\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"),
            ["patch.orig"]
        );
        assert_eq!(
            super::diff_paths(
                "diff patch.orig.orig patch.orig\n--- patch.orig.orig\n+++ patch.orig\n@@ -1 +1 @@\n-a\n+b\n"
            ),
            ["patch.orig"]
        );
        assert_eq!(
            super::diff_paths("--- patch.orig.orig\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"),
            ["patch.orig"]
        );
        assert_eq!(
            super::diff_paths("--- run.sh.orig\n+++ run.sh\n@@ -1 +1 @@\n-a\n+b\n"),
            ["run.sh"]
        );
    }

    #[test]
    fn diff_headers_keep_a_real_a_directory_that_is_not_a_git_prefix() {
        assert_eq!(
            super::diff_paths(
                "diff a/x.go.orig a/x.go\n--- a/x.go.orig\n+++ a/x.go\n@@ -1 +1 @@\n-a\n+b\n"
            ),
            ["a/x.go"]
        );
        assert_eq!(
            super::diff_paths("--- a/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["a/x.go"]
        );
        assert_eq!(
            super::diff_paths("--- a/x.go.orig\n+++ a/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["a/x.go"]
        );
        assert_eq!(
            super::diff_paths("--- b/x.go.orig\n+++ b/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["b/x.go"]
        );
        assert_eq!(
            super::diff_paths("--- a/a/x.go\n+++ b/a/x.go\n@@ -1 +1 @@\n-a\n+b\n"),
            ["a/x.go"]
        );
    }

    #[test]
    fn diff_format_rejects_a_header_naming_a_file_the_run_never_gave() {
        let diff = b"--- a/x.go.orig\n+++ a/x.go\n@@ -1 +1 @@\n-a\n+b\n";
        let err = super::diff_format("t", diff, Some(0i32), &["x.go"], super::DiffExit::Zero)
            .expect_err("a/x.go was never checked");
        assert!(matches!(err, ParseError::UnknownFile { path, .. } if path == "a/x.go"));
        let findings =
            super::diff_format("t", diff, Some(0i32), &["a/x.go"], super::DiffExit::Zero)
                .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "a/x.go");
    }

    #[cfg(windows)]
    #[test]
    fn diff_format_matches_a_checked_file_spelled_with_backslashes() {
        let diff = b"--- D:/w/x.go.orig\n+++ D:/w/x.go\n@@ -1 +1 @@\n-a\n+b\n";
        let findings = super::diff_format(
            "t",
            diff,
            Some(1i32),
            &["D:\\w\\x.go"],
            super::DiffExit::One,
        )
        .expect("parsed");
        assert_eq!(findings[0].file, "D:\\w\\x.go");
    }

    #[test]
    fn diff_format_reports_each_named_file_once() {
        let diff = b"--- a/x.go.orig\n+++ x.go\n@@ -1 +1 @@\n-a\n+b\n";
        let findings = super::diff_format("t", diff, Some(0i32), &["x.go"], super::DiffExit::Zero)
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "x.go");
        assert_eq!(findings[0].finding.message, "file is not formatted");
    }

    #[test]
    fn diff_format_holds_each_tool_to_its_own_exit_code() {
        let diff = b"--- a/x.go.orig\n+++ x.go\n@@ -1 +1 @@\n-a\n+b\n";
        for (exit, code, ok) in [
            (super::DiffExit::Zero, Some(0i32), true),
            (super::DiffExit::Zero, Some(1i32), false),
            (super::DiffExit::NonZero, Some(1i32), true),
            (super::DiffExit::NonZero, Some(0i32), false),
            (super::DiffExit::ZeroOrOne, Some(0i32), true),
            (super::DiffExit::ZeroOrOne, Some(1i32), true),
            (super::DiffExit::ZeroOrOne, Some(3i32), false),
            (super::DiffExit::One, Some(1i32), true),
            (super::DiffExit::One, Some(0i32), false),
            (super::DiffExit::One, Some(2i32), false),
        ] {
            let name = format!("{exit:?}");
            let got = super::diff_format("t", diff, code, &["x.go"], exit).is_ok();
            assert_eq!(got, ok, "{name} at {code:?}");
        }
        for exit in [
            super::DiffExit::Zero,
            super::DiffExit::NonZero,
            super::DiffExit::ZeroOrOne,
            super::DiffExit::One,
        ] {
            let actual = super::diff_format("t", b"", Some(0i32), &["x.go"], exit).expect("clean");
            assert!(actual.is_empty(), "{actual:?}");
        }
    }

    #[test]
    fn listed_paths_reports_each_listed_file_once() {
        let listed = b"\n  x.go  \n./x.go\n\nx.go\n";
        let findings =
            super::listed_paths("t", listed, Some(1i32), &["x.go"], &[], Spelling::Exact)
                .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "x.go");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        assert_eq!(
            findings[0].finding.start,
            TextPosition { line: 1, column: 1 }
        );
        assert!(matches!(
            super::listed_paths("t", b"y.go\n", Some(1i32), &["x.go"], &[], Spelling::Exact),
            Err(ParseError::UnknownFile { path, .. }) if path == "y.go"
        ));
    }

    #[test]
    fn listed_paths_skips_lines_that_name_no_file() {
        let listed = b"HEADER: none\nx.go\n";
        let findings = super::listed_paths(
            "t",
            listed,
            Some(1i32),
            &["x.go"],
            &["HEADER: none"],
            Spelling::Exact,
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        let actual = super::listed_paths(
            "t",
            b"HEADER: none\n",
            Some(0i32),
            &["x.go"],
            &["HEADER: none"],
            Spelling::Exact,
        )
        .expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn listed_paths_gates_an_empty_list_on_the_exit_code() {
        for code in [Some(3i32), None] {
            let err = super::listed_paths("t", b"", code, &["x.go"], &[], Spelling::Exact)
                .expect_err("a listed tool that named nothing");
            assert_eq!(
                err.to_string(),
                format!(
                    "t output is outside the pinned grammar: exit {} with no paths",
                    code_name(code)
                )
            );
        }
        assert!(matches!(
            super::listed_paths("t", &[0xff], Some(1i32), &["x.go"], &[], Spelling::Exact),
            Err(ParseError::Shape { .. })
        ));
    }

    #[test]
    fn listed_paths_reads_a_path_spelled_below_the_working_directory() {
        let cwd = Path::new("/w");
        let files = ["/w/sub/x.tf"];
        let findings = super::listed_paths(
            "t",
            b"sub/x.tf\n",
            Some(3i32),
            &files,
            &[],
            Spelling::Below(cwd),
        )
        .expect("parsed");
        assert_eq!(findings[0].file, "/w/sub/x.tf");
        assert!(matches!(
            super::listed_paths("t", b"sub/x.tf\n", Some(3i32), &files, &[], Spelling::Exact),
            Err(ParseError::UnknownFile { .. })
        ));
        assert!(matches!(
            super::listed_paths(
                "t",
                b"../w/sub/x.tf\n",
                Some(3i32),
                &files,
                &[],
                Spelling::Below(cwd)
            ),
            Err(ParseError::UnknownFile { .. })
        ));
    }
}
