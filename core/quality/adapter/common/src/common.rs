use dx_host::{Os, drive_prefix};
use dx_path_core::percent_decoded;
use dx_tool_sys::text::strip_ansi;
use std::path::Path;

use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const DEV_NULL: &str = "/dev/null";

const SHOWN_LINES: usize = 20;
const SHOWN_BYTES: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFinding {
    pub file: String,
    pub finding: Finding,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("{tool} analysis was incomplete: {detail}")]
    Incomplete { detail: String, tool: &'static str },
    #[error("{tool} output is not the pinned JSON grammar: {detail}")]
    Json { detail: String, tool: &'static str },
    #[error("{tool} output is outside the pinned grammar: {detail}")]
    Shape { detail: String, tool: &'static str },
    #[error("{tool} reported an unchecked file: {path}")]
    UnknownFile { path: String, tool: &'static str },
    #[error("vale needs a usable config: {detail}")]
    ValeConfig { detail: String },
}

impl ParseError {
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

#[derive(Debug, Clone, Copy)]
pub enum DiffExit {
    NonZero,
    One,
    Zero,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Spelling<'input> {
    Below(&'input Path),
    Exact,
}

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

#[must_use]
#[inline]
pub fn uri_path(path: &str) -> String {
    let decoded = String::from_utf8_lossy(&percent_decoded(path)).into_owned();
    match decoded.strip_prefix('/') {
        Some(rest) if dx_path_core::drive_rooted(rest) => rest.to_owned(),
        _ => decoded,
    }
}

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

fn exec_path(posix: &str) -> &str {
    let below = posix
        .rsplit_once("/execroot/")
        .and_then(|(_, tail)| tail.split_once('/'))
        .map_or(posix, |(_, rest)| rest);
    below.strip_prefix("./").unwrap_or(below)
}

fn below_bin(exec_path: &str) -> Option<&str> {
    let (_, output) = exec_path.strip_prefix("bazel-out/")?.split_once('/')?;
    output.strip_prefix("bin/")
}

#[must_use]
#[inline]
pub fn checked_source<'input>(files: &[&'input str], path: &str) -> Option<&'input str> {
    let posix = dx_path_core::posix_str(path);
    let relative = exec_path(&posix);
    [Some(posix.as_str()), Some(relative), below_bin(relative)]
        .into_iter()
        .flatten()
        .find_map(|wanted| {
            files
                .iter()
                .copied()
                .find(|file| dx_path_core::posix_str(file) == wanted)
        })
}

#[derive(Debug, PartialEq, Eq)]
pub enum UnconfiguredPath {
    BelowBin(String),
    Source(String),
}

#[must_use]
#[inline]
pub fn unconfigured_path(path: &str) -> UnconfiguredPath {
    let posix = dx_path_core::posix_str(path);
    let relative = exec_path(&posix);
    below_bin(relative).map_or_else(
        || UnconfiguredPath::Source(relative.to_owned()),
        |below| UnconfiguredPath::BelowBin(below.to_owned()),
    )
}

#[must_use]
#[inline]
pub fn external_source(path: &str) -> bool {
    let posix = dx_path_core::posix_str(path);
    let relative = exec_path(&posix);
    let below = below_bin(relative).unwrap_or(relative);
    below.starts_with('/')
        || dx_path_core::drive_rooted(below)
        || below.starts_with("external/")
        || below.starts_with("../")
}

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

#[inline]
pub fn known_spelled<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    let wanted = dx_path_core::posix(Path::new(path));
    files
        .iter()
        .copied()
        .find(|file| dx_path_core::posix(Path::new(file)) == wanted)
        .ok_or_else(|| ParseError::UnknownFile {
            path: path.to_owned(),
            tool,
        })
}

#[inline]
pub fn known_native<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    known_native_for(tool, files, path, Os::host())
}

#[inline]
pub fn known_native_for<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
    os: Os,
) -> Result<&'input str, ParseError> {
    if os == Os::Windows {
        known_spelled(tool, files, path)
    } else {
        known(tool, files, path)
    }
}

#[inline]
pub fn known_lexical<'input>(
    tool: &'static str,
    files: &[&'input str],
    path: &str,
) -> Result<&'input str, ParseError> {
    use std::path::{Component, PathBuf};
    let mut clean = PathBuf::new();
    let mut valid = true;
    let plain = dx_path_core::without_verbatim_str(path);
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

#[inline]
pub fn expect_harmless(
    tool: &'static str,
    line: &str,
    harmless: &[&str],
) -> Result<(), ParseError> {
    let text = line.trim();
    if text.is_empty() || harmless.iter().any(|start| text.starts_with(start)) {
        return Ok(());
    }
    Err(ParseError::shape(
        tool,
        format!("unrecognised output: {text}"),
    ))
}

#[inline]
pub fn extend_last(
    tool: &'static str,
    findings: &mut [FileFinding],
    line: &str,
) -> Result<(), ParseError> {
    let Some(last) = findings.last_mut() else {
        return expect_harmless(tool, line, &[]);
    };
    let text = line.trim();
    if !text.is_empty() {
        last.finding.message.push(' ');
        last.finding.message.push_str(text);
    }
    Ok(())
}

#[inline]
pub fn located<'input>(
    tool: &'static str,
    line: &'input str,
    files: &[&'input str],
) -> Result<(&'input str, &'input str), ParseError> {
    located_for(tool, line, files, Os::host())
}

#[inline]
pub fn located_for<'input>(
    tool: &'static str,
    line: &'input str,
    files: &[&'input str],
    os: Os,
) -> Result<(&'input str, &'input str), ParseError> {
    if let Some(found) = prefixed_for(line, files, os) {
        return Ok(found);
    }
    if !line.contains(':') {
        return Err(missing(tool, "location", line));
    }
    let skip = if dx_path_core::drive_rooted(line) {
        2
    } else {
        0
    };
    let end = line
        .get(skip..)
        .and_then(|tail| tail.find(':'))
        .map_or(line.len(), |at| at + skip);
    Err(ParseError::UnknownFile {
        path: line.get(..end).unwrap_or(line).to_owned(),
        tool,
    })
}

#[must_use]
#[inline]
pub fn prefixed<'input>(
    line: &'input str,
    files: &[&'input str],
) -> Option<(&'input str, &'input str)> {
    prefixed_for(line, files, Os::host())
}

fn prefixed_for<'input>(
    line: &'input str,
    files: &[&'input str],
    os: Os,
) -> Option<(&'input str, &'input str)> {
    files
        .iter()
        .copied()
        .filter_map(|file| {
            let head = line.get(..file.len())?;
            let same = head == file
                || (os == Os::Windows
                    && dx_path_core::posix_str(head) == dx_path_core::posix_str(file));
            if !same {
                return None;
            }
            line.get(file.len()..)?
                .strip_prefix(':')
                .map(|rest| (file, rest))
        })
        .max_by_key(|pair| pair.0.len())
}

#[must_use]
#[inline]
pub fn row_col(text: &str, sep: char) -> Option<(u64, u64)> {
    let (row, col) = text.split_once(sep)?;
    Some((row.trim().parse().ok()?, col.trim().parse().ok()?))
}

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

#[inline]
pub fn numbered(
    tool: &'static str,
    what: &str,
    line: &str,
    text: Option<&str>,
) -> Result<u64, ParseError> {
    let number = text.ok_or_else(|| missing(tool, what, line))?.trim();
    if number.is_empty() {
        return Ok(0);
    }
    let parsed: i64 = number
        .parse()
        .map_err(|error| ParseError::shape(tool, format!("malformed {what}: {line}: {error}")))?;
    Ok(parsed.try_into().unwrap_or_default())
}

#[must_use]
#[inline]
pub fn digits(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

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

#[must_use]
#[inline]
pub fn severity_finding(
    tool: &'static str,
    file: &str,
    severity: ToolSeverity,
    start: TextPosition,
    message: &str,
) -> FileFinding {
    let rule = if severity == ToolSeverity::Error {
        "error"
    } else {
        "warning"
    };
    finding(
        tool,
        file,
        rule.to_owned(),
        message.to_owned(),
        severity,
        start,
        ColumnEncoding::Utf8,
    )
}

#[inline]
pub fn unplaced(
    tool: &'static str,
    files: &[&str],
    rule_id: String,
    message: String,
    severity: ToolSeverity,
) -> Result<FileFinding, ParseError> {
    let Some(file) = files.first() else {
        return Err(ParseError::shape(
            tool,
            format!("no checked file to show this on: {message}"),
        ));
    };
    Ok(finding(
        tool,
        file,
        rule_id,
        message,
        severity,
        TextPosition::FILE,
        ColumnEncoding::Scalars,
    ))
}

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

#[inline]
pub fn exit_agrees(
    tool: &'static str,
    findings: Vec<FileFinding>,
    code: Option<i32>,
    dirty: i32,
    what: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    let detail = match (code, findings.is_empty()) {
        (Some(0i32), true) => return Ok(findings),
        (Some(0i32), false) => {
            format!("exit 0 with {} {what} lines (want none)", findings.len())
        }
        (Some(exit), empty) if exit == dirty => {
            if !empty {
                return Ok(findings);
            }
            format!("exit {dirty} without a {what} line")
        }
        _ => format!("exit {} (want 0 or {dirty})", code_name(code)),
    };
    Err(ParseError::shape(tool, detail))
}

#[inline]
pub fn require_error(
    tool: &'static str,
    findings: &[FileFinding],
    code: Option<i32>,
    output: &str,
) -> Result<(), ParseError> {
    let reported = findings
        .iter()
        .any(|entry| entry.finding.severity == ToolSeverity::Error);
    if code == Some(0i32) || reported {
        return Ok(());
    }
    Err(ParseError::shape(
        tool,
        format!(
            "exit {} without an error in a checked file:\n{}",
            code_name(code),
            last_lines(output)
        ),
    ))
}

#[must_use]
#[inline]
pub fn last_lines(output: &str) -> String {
    let kept: Vec<&str> = output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    if kept.is_empty() {
        return "no output".to_owned();
    }
    let joined = kept
        .get(kept.len().saturating_sub(SHOWN_LINES)..)
        .unwrap_or_default()
        .join("\n");
    let total = joined.len();
    let tail = joined
        .char_indices()
        .map(|(offset, _)| offset)
        .find(|&offset| total - offset <= SHOWN_BYTES)
        .and_then(|offset| joined.get(offset..))
        .filter(|tail| tail.len() < total);
    tail.map_or_else(|| joined.clone(), |tail| format!("...{tail}"))
}

#[must_use]
#[inline]
pub fn missing(tool: &'static str, what: &str, line: &str) -> ParseError {
    ParseError::shape(tool, format!("malformed {what}: {line}"))
}

#[must_use]
#[inline]
pub fn code_name(code: Option<i32>) -> String {
    code.map_or_else(|| "signal".to_owned(), |code| code.to_string())
}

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
    Ok(finding(
        tool,
        checked,
        rule,
        message,
        severity,
        off.get("location")
            .map_or(TextPosition::FILE, json_position),
        ColumnEncoding::Scalars,
    ))
}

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
    let missing = lines
        .iter()
        .find_map(|line| Some((line, rubocop_missing(line)?)));
    let never_ran = missing.is_some() && stdout.trim_ascii().is_empty();
    if never_ran || !matches!(code, Some(0i32 | 1i32)) {
        let reason = missing.map_or_else(
            || {
                lines
                    .iter()
                    .find(|line| !line.is_empty())
                    .map_or("no stderr", String::as_str)
                    .to_owned()
            },
            |(line, hint)| format!("{line}; {hint}"),
        );
        return Err(ParseError::Shape {
            detail: format!("exit {} : {reason}", code_name(code)),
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

fn rubocop_missing(line: &str) -> Option<String> {
    let name = match line.split_once("cannot load such file -- ") {
        Some((_, name)) => {
            let name = name.trim();
            name.strip_suffix(" (LoadError)").unwrap_or(name)
        }
        None => line.strip_prefix("Unable to find gem ")?.split_once(';')?.0,
    };
    if name.starts_with(['.', '/']) || drive_prefix(name) {
        return Some(format!(
            "the check does not have the file {name}: list it below `require` in your RuboCop config, with a path that starts with `./`"
        ));
    }
    Some(format!(
        "RuboCop does not have the gem `{name}`: add it to your Gemfile.lock, and use the RuboCop from there with `common --@rules_dx//config:tool_rubocop=@gems//bin:rubocop` in .bazelrc"
    ))
}

#[inline]
#[must_use]
pub fn rubocop_shown_stderr(stderr: &[u8], cwd: &Path) -> Vec<u8> {
    let decoded = String::from_utf8_lossy(stderr);
    let text = strip_ansi(&decoded);
    let project = format!("{}/", cwd.to_string_lossy().replace('\\', "/"));
    let mut shown: Vec<&str> = text
        .lines()
        .map(|line| line.strip_prefix("\tfrom ").unwrap_or(line))
        .filter(|line| !is_ruby_frame(line) || line.replace('\\', "/").starts_with(&project))
        .collect();
    let Some(at) = shown
        .iter()
        .position(|line| rubocop_missing(line).is_some())
    else {
        return stderr.to_vec();
    };
    let mut error = shown.split_off(at);
    error.sort_by_key(|line| !is_ruby_frame(line));
    shown.append(&mut error);
    shown.join("\n").into_bytes()
}

fn is_ruby_frame(line: &str) -> bool {
    let Some((place, method)) = line.split_once(":in ") else {
        return false;
    };
    let numbered = place
        .rsplit_once(':')
        .is_some_and(|(_, number)| number.parse::<u32>().is_ok());
    let quoted = method
        .strip_prefix(['\'', '`'])
        .and_then(|name| name.strip_suffix('\''))
        .is_some_and(|name| !name.contains('\''));
    numbered && quoted
}

fn rubocop_error_summary(line: &str) -> bool {
    let Some((count, rest)) = line.split_once(' ') else {
        return false;
    };
    !count.is_empty()
        && count.bytes().all(|byte| byte.is_ascii_digit())
        && matches!(rest, "error occurred:" | "errors occurred:")
}

#[inline]
pub fn diff_format(
    tool: &'static str,
    bytes: &[u8],
    code: Option<i32>,
    files: &[&str],
    exit: DiffExit,
) -> Result<Vec<FileFinding>, ParseError> {
    diff_format_for(tool, bytes, code, files, exit, Os::host())
}

#[inline]
pub fn diff_format_for(
    tool: &'static str,
    bytes: &[u8],
    code: Option<i32>,
    files: &[&str],
    exit: DiffExit,
    os: Os,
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
    unformatted(tool, files, &paths, os)
}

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
        findings.push(unformatted_file(tool, checked));
    }
    Ok(findings)
}

#[inline]
pub fn rewrite_format(
    tool: &'static str,
    stdout: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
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
    Ok(vec![unformatted_file(tool, file)])
}

#[inline]
pub fn json_text<'input>(
    tool: &'static str,
    value: &'input serde_json::Value,
    key: &str,
) -> Result<&'input str, ParseError> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ParseError::shape(tool, format!("missing {key}")))
}

#[must_use]
#[inline]
pub fn json_position(value: &serde_json::Value) -> TextPosition {
    let number = |key: &str| value.get(key).and_then(serde_json::Value::as_u64);
    TextPosition::reported(number("line"), number("column"))
}

#[inline]
#[must_use]
pub fn excerpt(out: &str) -> String {
    let text = out
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join("; ");
    if text.is_empty() {
        "no output".to_owned()
    } else {
        text
    }
}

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
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    paths
        .iter()
        .map(|path| {
            Ok(unformatted_file(
                tool,
                known_native_for(tool, files, path, os)?,
            ))
        })
        .collect()
}

#[must_use]
#[inline]
pub fn unformatted_file(tool: &'static str, file: &str) -> FileFinding {
    unformatted_at(tool, file, 0, 0, ColumnEncoding::Scalars)
}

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

#[cfg(test)]
mod tests {
    use dx_host::Os;
    use std::path::Path;

    use super::{
        FileFinding, ParseError, SHOWN_BYTES, SHOWN_LINES, Spelling, UnconfiguredPath,
        checked_source, code_name, columned, digits, exit_agrees, expect_harmless, extend_last,
        external_source, finding, json_position, known, known_native_for, known_relative,
        last_lines, lines, located, missing, numbered, path_row_col, prefixed, prefixed_for,
        require_error, require_findings, row_col, severity_finding, unconfigured_path, unplaced,
        uri_path,
    };
    use crate::{ColumnEncoding, Finding, Place, TextPosition, ToolSeverity};

    #[test]
    fn a_link_below_bin_is_the_checked_source_and_a_generated_file_is_none() {
        let files = ["pkg/lib.rs", r"pkg\win.rs", "/s/lib.rs"];
        for (path, checked) in [
            ("pkg/lib.rs", Some("pkg/lib.rs")),
            ("./pkg/lib.rs", Some("pkg/lib.rs")),
            (r"pkg\lib.rs", Some("pkg/lib.rs")),
            ("pkg/win.rs", Some(r"pkg\win.rs")),
            ("/s/lib.rs", Some("/s/lib.rs")),
            ("bazel-out/k8-fastbuild/bin/pkg/lib.rs", Some("pkg/lib.rs")),
            (r"bazel-out\x64\bin\pkg\lib.rs", Some("pkg/lib.rs")),
            ("/b/execroot/_main/pkg/lib.rs", Some("pkg/lib.rs")),
            (
                "/b/execroot/_main/bazel-out/k8-fastbuild/bin/pkg/lib.rs",
                Some("pkg/lib.rs"),
            ),
            ("bazel-out/k8-fastbuild/bin/pkg/generated.rs", None),
            ("bazel-out/k8-fastbuild/bin/other/pkg/lib.rs", None),
            ("bazel-out/k8-fastbuild/bin/external/dep/pkg/lib.rs", None),
            ("bazel-out/k8-fastbuild/testlogs/pkg/lib.rs", None),
            ("external/dep/pkg/lib.rs", None),
            ("other/pkg/lib.rs", None),
        ] {
            assert_eq!(checked_source(&files, path), checked, "{path}");
        }
    }

    #[test]
    fn an_unconfigured_path_does_not_name_the_configuration() {
        let below = || UnconfiguredPath::BelowBin("pkg/x.rs".to_owned());
        let source = || UnconfiguredPath::Source("pkg/x.rs".to_owned());
        for (path, want) in [
            ("bazel-out/k8-fastbuild/bin/pkg/x.rs", below()),
            ("bazel-out/k8-opt-ST-1a2b/bin/pkg/x.rs", below()),
            (r"bazel-out\x64\bin\pkg\x.rs", below()),
            ("/b/execroot/_main/bazel-out/cfg/bin/pkg/x.rs", below()),
            ("pkg/x.rs", source()),
            ("/b/execroot/_main/pkg/x.rs", source()),
        ] {
            assert_eq!(unconfigured_path(path), want, "{path}");
        }
    }

    #[test]
    fn only_a_file_outside_the_workspace_is_external() {
        for (path, external) in [
            ("/rustc/abc/library/core/src/x.rs", true),
            (r"C:\toolchain\x.rs", true),
            ("external/dep/lib.rs", true),
            ("../dep/lib.rs", true),
            ("bazel-out/k8-fastbuild/bin/external/dep/lib.rs", true),
            ("/b/execroot/_main/external/dep/lib.rs", true),
            ("/b/execroot/_main/pkg/lib.rs", false),
            ("bazel-out/k8-fastbuild/bin/pkg/generated.rs", false),
            ("pkg/external/lib.rs", false),
            ("clippy.toml", false),
        ] {
            assert_eq!(external_source(path), external, "{path}");
        }
    }

    #[test]
    fn a_line_that_is_not_known_to_be_harmless_is_an_error() {
        const HARMLESS: &[&str] = &["Proceeding with analysis", "done in"];
        for (line, harmless) in [
            ("", true),
            ("  Proceeding with analysis...", true),
            (" done in 0m0.08s", true),
            ("not done in time", false),
            ("dialyzer: something new", false),
        ] {
            let result = expect_harmless("dialyzer", line, HARMLESS);
            assert_eq!(result.err().is_none(), harmless, "{line}");
        }
    }

    #[test]
    fn a_line_without_a_place_continues_the_finding_before_it() {
        let mut findings = Vec::new();
        assert!(extend_last("opa", &mut findings, "").err().is_none());
        assert!(extend_last("opa", &mut findings, "boom").err().is_some());
        findings.push(finding(
            "opa",
            "/s/a.rego",
            String::new(),
            "first".to_owned(),
            ToolSeverity::Error,
            TextPosition { line: 1, column: 1 },
            ColumnEncoding::Scalars,
        ));
        for line in ["", "  second"] {
            assert!(extend_last("opa", &mut findings, line).err().is_none());
        }
        assert_eq!(findings[0].finding.message, "first second");
    }

    #[test]
    fn a_uri_path_loses_its_first_slash_only_before_a_drive() {
        for (path, want) in [
            ("/s/my%20dir/a.lua", "/s/my dir/a.lua"),
            ("/C:/w/a.lua", "C:/w/a.lua"),
            ("/c%3A/w/a.lua", "c:/w/a.lua"),
            ("/9:/w/a.lua", "/9:/w/a.lua"),
            ("/C:x/a.lua", "/C:x/a.lua"),
            ("srv/share/a.lua", "srv/share/a.lua"),
        ] {
            assert_eq!(uri_path(path), want, "{path}");
        }
    }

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
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            assert_eq!(
                known_native_for("biome", &files, "src/a.js", os),
                Ok("src/a.js")
            );
            assert!(matches!(
                known_native_for("biome", &files, "src/b.js", os),
                Err(ParseError::UnknownFile { .. })
            ));
        }
        assert!(matches!(
            known_native_for("biome", &files, "src\\a.js", Os::Linux),
            Err(ParseError::UnknownFile { .. })
        ));
        assert_eq!(
            known_native_for("biome", &files, "src\\a.js", Os::Windows),
            Ok("src/a.js")
        );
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
        assert_eq!(
            prefixed_for(r"m\a.py:1: x", &files, Os::Windows),
            Some(("m/a.py", "1: x"))
        );
        assert_eq!(prefixed_for(r"m\a.py:1: x", &files, Os::Linux), None);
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
    fn numbered_reads_a_missing_or_negative_number_as_none() {
        for (text, want) in [
            ("", 0),
            (" ", 0),
            ("-1", 0),
            ("0", 0),
            ("7", 7),
            (" 12 ", 12),
        ] {
            assert_eq!(
                numbered("elvis", "line", "l", Some(text)).expect("read"),
                want,
                "{text}"
            );
        }
    }

    #[test]
    fn numbered_names_the_field_it_could_not_read() {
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
    fn json_position_reads_absent_numbers_as_none() {
        for (value, line, column) in [
            (r#"{"line": 3, "column": 7}"#, 3, 7),
            (r#"{"line": 3}"#, 3, 0),
            (r#"{"line": null, "column": null}"#, 0, 0),
            (r#"{"line": -1, "column": 0}"#, 0, 0),
            ("null", 0, 0),
        ] {
            assert_eq!(
                json_position(&serde_json::from_str(value).expect("json")),
                TextPosition { column, line },
                "{value}"
            );
        }
    }

    #[test]
    fn a_finding_without_a_file_is_shown_on_the_first_checked_file() {
        let show = |files: &[&str]| {
            unplaced(
                "cue",
                files,
                "R1".to_owned(),
                "import failed".to_owned(),
                ToolSeverity::Error,
            )
        };
        let found = show(&["/s/a.cue", "/s/b.cue"]).expect("shown");
        assert_eq!(found.file, "/s/a.cue");
        assert_eq!(found.finding.message, "import failed");
        assert_eq!(found.finding.place(), Place::File);
        let error = show(&[]).expect_err("nothing was checked");
        assert!(error.to_string().contains("import failed"), "{error}");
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
    fn digits_reads_only_plain_numbers() {
        for (text, number) in [
            ("0", Some(0)),
            ("042", Some(42)),
            ("", None),
            ("+1", None),
            ("-1", None),
            (" 1", None),
            ("1a", None),
            ("99999999999999999999", None),
        ] {
            assert_eq!(digits(text), number, "{text:?}");
        }
    }

    #[test]
    fn severity_finding_names_the_rule_after_the_severity() {
        for (severity, rule) in [
            (ToolSeverity::Error, "error"),
            (ToolSeverity::Warning, "warning"),
        ] {
            let found = severity_finding("probe", "a.x", severity, TextPosition::FILE, "bad");
            assert_eq!(found.finding.rule_id, rule);
            assert_eq!(found.finding.severity, severity);
        }
    }

    #[test]
    fn exit_agrees_only_when_the_code_matches_the_findings() {
        let found = vec![severity_finding(
            "probe",
            "a.x",
            ToolSeverity::Error,
            TextPosition::FILE,
            "bad",
        )];
        for (findings, code, refused) in [
            (Vec::new(), Some(0), None),
            (found.clone(), Some(2), None),
            (
                found.clone(),
                Some(0),
                Some("exit 0 with 1 violation lines (want none)"),
            ),
            (Vec::new(), Some(2), Some("exit 2 without a violation line")),
            (found, Some(1), Some("exit 1 (want 0 or 2)")),
            (Vec::new(), None, Some("exit signal (want 0 or 2)")),
        ] {
            let expected = match refused {
                None => Ok(findings.clone()),
                Some(detail) => Err(ParseError::shape("probe", detail)),
            };
            assert_eq!(
                exit_agrees("probe", findings, code, 2, "violation"),
                expected
            );
        }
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
    fn require_error_names_the_output_of_a_failed_run_without_an_error() {
        let entry = |severity| {
            vec![finding(
                "swiftc",
                "a.swift",
                String::new(),
                "m".to_owned(),
                severity,
                TextPosition { line: 1, column: 1 },
                ColumnEncoding::Utf8,
            )]
        };
        for (findings, code, output, shown) in [
            (Vec::new(), Some(0i32), "banner\n", None),
            (entry(ToolSeverity::Warning), Some(0i32), "", None),
            (entry(ToolSeverity::Error), Some(1i32), "", None),
            (Vec::new(), Some(1i32), "", Some("exit 1 ")),
            (Vec::new(), Some(1i32), "\n \n", Some("no output")),
            (Vec::new(), None, "crashed\n", Some("crashed")),
            (
                entry(ToolSeverity::Warning),
                Some(1i32),
                "a.swift:1:1: warning: m\n\nerror: no such module\n",
                Some("error: no such module"),
            ),
        ] {
            let result = require_error("swiftc", &findings, code, output);
            match shown {
                None => assert_eq!(result, Ok(()), "{output}"),
                Some(text) => {
                    let message = result.expect_err("a failed run").to_string();
                    assert!(message.contains(text), "{message}");
                }
            }
        }
    }

    #[test]
    fn last_lines_keeps_the_end_of_a_long_output() {
        let many = last_lines(&format!("{}last\n", "line\n".repeat(100)));
        assert_eq!(many.lines().count(), SHOWN_LINES);
        assert!(many.ends_with("last"), "{many}");
        let wide = last_lines(&format!("{}\u{e9}last", "\u{e9}".repeat(SHOWN_BYTES)));
        assert!(wide.starts_with("..."), "{wide}");
        assert!(wide.ends_with("last"), "{wide}");
        assert!(wide.len() <= SHOWN_BYTES + 3, "{wide}");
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

    #[test]
    fn diff_format_matches_a_checked_file_spelled_with_backslashes() {
        let diff = b"--- D:/w/x.go.orig\n+++ D:/w/x.go\n@@ -1 +1 @@\n-a\n+b\n";
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            let findings = super::diff_format_for(
                "t",
                diff,
                Some(1i32),
                &["D:\\w\\x.go"],
                super::DiffExit::One,
                os,
            )
            .expect("parsed");
            assert_eq!(findings[0].file, "D:\\w\\x.go", "{os:?}");
        }
    }

    #[test]
    fn diff_format_reports_each_named_file_once() {
        let diff = b"--- a/x.go.orig\n+++ x.go\n@@ -1 +1 @@\n-a\n+b\n";
        let findings = super::diff_format("t", diff, Some(0i32), &["x.go"], super::DiffExit::Zero)
            .expect("parsed");
        assert_eq!(findings, [super::unformatted_file("t", "x.go")]);
    }

    #[test]
    fn an_unformatted_file_is_a_finding_on_the_file() {
        let found = super::unformatted_file("t", "x.go");
        assert_eq!(found.file, "x.go");
        assert_eq!(found.finding.message, "file is not formatted");
        assert_eq!(found.finding.severity, ToolSeverity::Warning);
        assert_eq!(found.finding.place(), Place::File);
    }

    #[test]
    fn rewrite_format_reports_a_file_the_tool_would_change() {
        for (input, want) in [
            ("a = 1\n", vec![]),
            ("a  =  1\n", vec![super::unformatted_file("t", "x.py")]),
        ] {
            let found =
                super::rewrite_format("t", b"a = 1\n", Some(0i32), input.as_bytes(), "x.py")
                    .expect("parsed");
            assert_eq!(found, want, "{input}");
        }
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
        assert_eq!(findings, [super::unformatted_file("t", "x.go")]);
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
