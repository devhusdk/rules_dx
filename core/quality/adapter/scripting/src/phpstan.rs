use quality_finding::{ColumnEncoding, ToolSeverity};

use quality_finding::common::{
    FileFinding, ParseError, as_text, code_name, excerpt, finding, json_position, require_findings,
};

const TOOL: &str = "phpstan";

const ALL_EXCLUDED: &str = "[ERROR] No files found to analyse.";

const UNUSED_PUBLIC: [&str; 3] = [
    "phpstan/public.method.unused",
    "phpstan/public.property.unused",
    "phpstan/public.classConstant.unused",
];

#[inline]
pub fn parse_phpstan(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if !matches!(code, Some(0i32 | 1i32)) {
        let out = as_text(TOOL, stdout)?;
        return Err(ParseError::shape(
            TOOL,
            format!("exit {}: {}", code_name(code), excerpt(out)),
        ));
    }
    let text = as_text(TOOL, stdout)?;
    if text.trim().is_empty() && String::from_utf8_lossy(stderr).contains(ALL_EXCLUDED) {
        return Ok(Vec::new());
    }
    let report: serde_json::Value = serde_json::from_str(text.trim())
        .map_err(|err| ParseError::shape(TOOL, format!("output is not JSON: {err}")))?;
    let general = report
        .get("errors")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| ParseError::shape(TOOL, "report without errors".to_owned()))?;
    if !general.is_empty() {
        let texts: Vec<&str> = general
            .iter()
            .map(|error| error.as_str().unwrap_or("not text"))
            .collect();
        return Err(ParseError::shape(
            TOOL,
            format!("{} general error(s): {}", texts.len(), texts.join("; ")),
        ));
    }
    let mut findings: Vec<FileFinding> = Vec::new();
    let mut dependency_trait = false;
    let listed = report.get("files");
    match listed.and_then(serde_json::Value::as_object) {
        Some(by_file) => {
            for (key, entry) in by_file {
                let (path, in_context) = match key
                    .strip_suffix(')')
                    .and_then(|inner| inner.split_once(" (in context of "))
                {
                    Some((path, _)) => (path, true),
                    None => (key.as_str(), false),
                };
                if !files.contains(&path) {
                    dependency_trait |= in_context;
                    continue;
                }
                let messages = entry
                    .get("messages")
                    .and_then(serde_json::Value::as_array)
                    .ok_or_else(|| ParseError::shape(TOOL, format!("{path} without messages")))?;
                for message in messages {
                    findings.push(one(path, message)?);
                }
            }
        }
        None if listed
            .and_then(serde_json::Value::as_array)
            .is_some_and(Vec::is_empty) => {}
        None => return Err(ParseError::shape(TOOL, "report without files".to_owned())),
    }
    findings.sort_by(|left, right| {
        (&left.file, left.finding.start.line, &left.finding.rule_id).cmp(&(
            &right.file,
            right.finding.start.line,
            &right.finding.rule_id,
        ))
    });
    if findings.is_empty() && dependency_trait {
        return Ok(findings);
    }
    require_findings(TOOL, &findings, code)?;
    if code == Some(0i32) && !findings.is_empty() {
        return Err(ParseError::shape(
            TOOL,
            "exit 0 with diagnostics".to_owned(),
        ));
    }
    Ok(findings)
}

fn one(path: &str, message: &serde_json::Value) -> Result<FileFinding, ParseError> {
    let text = message
        .get("message")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ParseError::shape(TOOL, format!("{path} message is not text")))?;
    let rule = message
        .get("identifier")
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty())
        .map_or_else(|| "phpstan/error".to_owned(), |id| format!("phpstan/{id}"));
    let mut full = text.to_owned();
    if let Some(tip) = message
        .get("tip")
        .and_then(serde_json::Value::as_str)
        .filter(|tip| !tip.is_empty())
    {
        full.push(' ');
        full.push_str(tip);
    }
    let severity = if UNUSED_PUBLIC.contains(&rule.as_str()) {
        ToolSeverity::Info
    } else {
        ToolSeverity::Error
    };
    Ok(finding(
        TOOL,
        path,
        rule,
        full,
        severity,
        json_position(message),
        ColumnEncoding::Scalars,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FINDINGS: &str = r#"{"totals":{"errors":0,"file_errors":3},"files":{"/s/a.php":{"errors":2,"messages":[{"message":"Method A::f() should return int but returns string.","line":7,"ignorable":true,"identifier":"return.type"},{"message":"Call to an undefined method A::g().","line":4,"ignorable":true,"tip":"Did you mean f?"}]},"/s/dep.php":{"errors":1,"messages":[{"message":"dep","line":1,"ignorable":true,"identifier":"x.y"}]}},"errors":[]}"#;

    #[test]
    fn phpstan_reports_owned_findings_with_rules_and_tips() {
        let found =
            parse_phpstan(FINDINGS.as_bytes(), b"", Some(1i32), &["/s/a.php"]).expect("parsed");
        let seen: Vec<_> = found
            .iter()
            .map(|entry| {
                (
                    entry.file.as_str(),
                    entry.finding.start.line,
                    entry.finding.rule_id.as_str(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                ("/s/a.php", 4, "phpstan/error"),
                ("/s/a.php", 7, "phpstan/return.type"),
            ]
        );
        assert_eq!(
            found[0].finding.message,
            "Call to an undefined method A::g(). Did you mean f?"
        );
    }

    #[test]
    fn phpstan_unused_public_findings_are_info() {
        let out = br#"{"totals":{"errors":0,"file_errors":2},"files":{"/s/a.php":{"errors":2,"messages":[{"message":"Public method A::f() is never used","line":3,"identifier":"public.method.unused"},{"message":"bad","line":4,"identifier":"x.y"}]}},"errors":[]}"#;
        let found = parse_phpstan(out, b"", Some(1i32), &["/s/a.php"]).expect("parsed");
        assert_eq!(found[0].finding.severity, ToolSeverity::Info);
        assert_eq!(found[1].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn phpstan_clean_run_has_no_findings() {
        let out = br#"{"totals":{"errors":0,"file_errors":0},"files":[],"errors":[]}"#;
        let actual = parse_phpstan(out, b"", Some(0i32), &["/s/a.php"]).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn phpstan_with_every_file_excluded_has_no_findings() {
        let excluded = b"\n [ERROR] No files found to analyse.   \n\n";
        let files = ["/s/a.php"];
        let actual = parse_phpstan(b"", excluded, Some(1i32), &files).expect("excluded");
        assert!(actual.is_empty(), "{actual:?}");
        for (stderr, code, want) in [(&b""[..], 1i32, "JSON"), (&excluded[..], 255i32, "255")] {
            let err = parse_phpstan(b"", stderr, Some(code), &files).expect_err("failed");
            assert!(err.to_string().contains(want), "{err}");
        }
    }

    #[test]
    fn phpstan_findings_in_other_files_alone_are_an_error_on_exit_one() {
        let err = parse_phpstan(FINDINGS.as_bytes(), b"", Some(1i32), &["/s/other.php"])
            .expect_err("no owned");
        assert!(err.to_string().contains("no diagnostics"), "{err}");
    }

    #[test]
    fn phpstan_trait_context_keys_map_to_the_trait_file() {
        let out = br#"{"totals":{"errors":0,"file_errors":2},"files":{"/s/t.php (in context of class A)":{"errors":1,"messages":[{"message":"bad","line":3,"identifier":"x.y"}]},"/d/dep.php (in context of class A)":{"errors":1,"messages":[{"message":"dep","line":1}]}},"errors":[]}"#;
        let found = parse_phpstan(out, b"", Some(1i32), &["/s/t.php", "/s/a.php"]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/s/t.php");
        let dep_only = parse_phpstan(out, b"", Some(1i32), &["/s/a.php"]).expect("dependency only");
        assert!(dep_only.is_empty(), "{dep_only:?}");
    }

    #[test]
    fn phpstan_general_errors_fail_the_run() {
        let out = br#"{"totals":{"errors":2,"file_errors":0},"files":[],"errors":["Ignored error pattern #a# was not matched in reported errors.","Path /s/x.php does not exist"]}"#;
        let err = parse_phpstan(out, b"", Some(1i32), &["/s/a.php"]).expect_err("general");
        for text in ["#a# was not matched", "/s/x.php does not exist"] {
            assert!(err.to_string().contains(text), "{err}");
        }
    }

    #[test]
    fn phpstan_crash_signal_and_garbage_fail_the_run() {
        let err = parse_phpstan(b"Fatal error: out of memory\n", b"", Some(255i32), &[])
            .expect_err("crash");
        assert!(err.to_string().contains("255"), "{err}");
        assert!(parse_phpstan(b"", b"", None, &[]).err().is_some());
        assert!(
            parse_phpstan(b"not json", b"", Some(1i32), &[])
                .err()
                .is_some()
        );
        assert!(parse_phpstan(b"{}", b"", Some(0i32), &[]).err().is_some());
    }
}
