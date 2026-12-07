//! Parser for luals output.

use quality_adapter::{ColumnEncoding, TextPosition, ToolSeverity};

use quality_adapter::parsers::common::{FileFinding, ParseError, as_text, finding};

const TOOL: &str = "luals";

/// Parses luals.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_luals(stdout: &[u8], files: &[&str]) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, stdout)?;
    let report: serde_json::Value = serde_json::from_str(text.trim())
        .map_err(|err| ParseError::shape(TOOL, format!("report is not JSON: {err}")))?;
    let by_uri = match report {
        serde_json::Value::Array(ref empty) if empty.is_empty() => return Ok(Vec::new()),
        serde_json::Value::Object(ref map) => map,
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_)
        | serde_json::Value::Array(_) => {
            return Err(ParseError::shape(
                TOOL,
                "report is not an object".to_owned(),
            ));
        }
    };
    let mut findings: Vec<FileFinding> = Vec::new();
    for (uri, entries) in by_uri {
        let uri_file = uri_path(uri)
            .ok_or_else(|| ParseError::shape(TOOL, format!("key {uri} is not a file URI")))?;
        let Some(path) = files.iter().find(|file| same_path(file, &uri_file)) else {
            continue;
        };
        let list = entries
            .as_array()
            .ok_or_else(|| ParseError::shape(TOOL, format!("{path} diagnostics are not a list")))?;
        for entry in list {
            findings.push(one(path, entry)?);
        }
    }
    findings.sort_by(|left, right| {
        (
            &left.file,
            left.finding.start.line,
            left.finding.start.column,
        )
            .cmp(&(
                &right.file,
                right.finding.start.line,
                right.finding.start.column,
            ))
    });
    Ok(findings)
}

fn one(path: &str, entry: &serde_json::Value) -> Result<FileFinding, ParseError> {
    let message = entry
        .get("message")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ParseError::shape(TOOL, format!("{path} message is not text")))?;
    let start = entry
        .get("range")
        .and_then(|range| range.get("start"))
        .ok_or_else(|| ParseError::shape(TOOL, format!("{path} diagnostic without a range")))?;
    let at = |key: &str| start.get(key).and_then(serde_json::Value::as_u64);
    let line = at("line")
        .ok_or_else(|| ParseError::shape(TOOL, format!("{path} range without a line")))?;
    let column = at("character").unwrap_or(0);
    let rule = entry
        .get("code")
        .and_then(|code| {
            code.as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .or_else(|| code.as_number().map(ToString::to_string))
        })
        .map_or_else(|| "luals/error".to_owned(), |code| format!("luals/{code}"));
    let severity = match entry.get("severity").and_then(serde_json::Value::as_u64) {
        Some(1) | None => ToolSeverity::Error,
        Some(2) => ToolSeverity::Warning,
        Some(_) => ToolSeverity::Info,
    };
    Ok(finding(
        TOOL,
        path,
        rule,
        message.to_owned(),
        severity,
        TextPosition {
            line: line.saturating_add(1),
            column: column.saturating_add(1),
        },
        ColumnEncoding::Utf16,
    ))
}

fn same_path(left: &str, right: &str) -> bool {
    fn normal(path: &str) -> String {
        let mut out = path.replace('\\', "/");
        if out.as_bytes().get(1) == Some(&b':')
            && let Some(drive) = out.get_mut(..1)
        {
            drive.make_ascii_lowercase();
        }
        out
    }
    normal(left) == normal(right)
}

fn uri_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let mut remaining = rest.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(remaining.len());
    loop {
        match *remaining {
            [b'%', ref high, ref low, ref tail @ ..] => {
                let pair = [*high, *low];
                let hex = core::str::from_utf8(&pair).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                remaining = tail;
            }
            [ref byte, ref tail @ ..] => {
                out.push(*byte);
                remaining = tail;
            }
            [] => break,
        }
    }
    let path = String::from_utf8(out).ok()?;
    if matches!(path.as_bytes(), [b'/', drive, b':', ..] if drive.is_ascii_alphabetic()) {
        return path.get(1..).map(str::to_owned);
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = r#"{"file:///s/a.lua":[{"code":"undefined-global","message":"Undefined global `x`.","range":{"start":{"line":5,"character":6},"end":{"line":5,"character":7}},"severity":2,"source":"Lua Diagnostics."},{"code":"param-type-mismatch","message":"Cannot assign `string` to parameter `integer`.","range":{"start":{"line":4,"character":12},"end":{"line":4,"character":15}},"severity":1}],"file:///s/dx-luals/mod/dep.lua":[{"code":"x","message":"dep","range":{"start":{"line":0,"character":0}},"severity":2}]}"#;

    #[test]
    fn luals_reports_owned_findings_sorted_with_rules_and_severities() {
        let found = parse_luals(REPORT.as_bytes(), &["/s/a.lua"]).expect("parsed");
        let seen: Vec<_> = found
            .iter()
            .map(|entry| {
                (
                    entry.file.as_str(),
                    entry.finding.start.line,
                    entry.finding.start.column,
                    entry.finding.rule_id.as_str(),
                    entry.finding.severity,
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                (
                    "/s/a.lua",
                    5,
                    13,
                    "luals/param-type-mismatch",
                    ToolSeverity::Error
                ),
                (
                    "/s/a.lua",
                    6,
                    7,
                    "luals/undefined-global",
                    ToolSeverity::Warning
                ),
            ]
        );
    }

    #[test]
    fn luals_clean_reports_have_no_findings() {
        let array = parse_luals(b"[]", &["/s/a.lua"]).expect("array");
        assert!(array.is_empty(), "{array:?}");
        let object = parse_luals(b"{}", &["/s/a.lua"]).expect("object");
        assert!(object.is_empty(), "{object:?}");
        let library = parse_luals(REPORT.as_bytes(), &["/s/other.lua"]).expect("library only");
        assert!(library.is_empty(), "{library:?}");
    }

    #[test]
    fn luals_decodes_percent_escapes_and_windows_drives() {
        let report = r#"{"file:///s/my%20dir/a.lua":[{"message":"m","range":{"start":{"line":0,"character":0}},"severity":3,"code":7}],"file:///C:/w/b.lua":[{"message":"m","range":{"start":{"line":0,"character":0}},"severity":4}]}"#;
        let found =
            parse_luals(report.as_bytes(), &["/s/my dir/a.lua", "C:/w/b.lua"]).expect("parsed");
        let seen: Vec<_> = found
            .iter()
            .map(|entry| (entry.file.as_str(), entry.finding.rule_id.as_str()))
            .collect();
        assert_eq!(
            seen,
            vec![
                ("/s/my dir/a.lua", "luals/7"),
                ("C:/w/b.lua", "luals/error")
            ]
        );
        assert!(
            found
                .iter()
                .all(|entry| entry.finding.severity == ToolSeverity::Info)
        );
    }

    #[test]
    fn luals_matches_a_windows_uri_to_the_backslash_path_it_was_given() {
        let report = r#"{"file:///c%3A/w/lib/b.lua":[{"message":"m","range":{"start":{"line":0,"character":0}},"severity":4}]}"#;
        let found = parse_luals(report.as_bytes(), &["C:\\w\\lib\\b.lua"]).expect("parsed");
        let seen: Vec<_> = found.iter().map(|entry| entry.file.as_str()).collect();
        assert_eq!(seen, vec!["C:\\w\\lib\\b.lua"]);
    }

    #[test]
    fn luals_malformed_reports_fail_the_run() {
        assert!(parse_luals(b"", &[]).err().is_some());
        assert!(parse_luals(b"not json", &[]).err().is_some());
        assert!(parse_luals(b"\"x\"", &[]).err().is_some());
        assert!(
            parse_luals(br#"{"/s/a.lua":[]}"#, &["/s/a.lua"])
                .err()
                .is_some()
        );
        assert!(
            parse_luals(br#"{"file:///s/a.lua":{}}"#, &["/s/a.lua"])
                .err()
                .is_some()
        );
        assert!(
            parse_luals(br#"{"file:///s/a.lua":[{"message":"m"}]}"#, &["/s/a.lua"])
                .err()
                .is_some()
        );
    }
}
