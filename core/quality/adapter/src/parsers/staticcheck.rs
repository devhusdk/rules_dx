use super::common::{FileFinding, ParseError, code_name, finding, json_position, known, unplaced};
use crate::{ColumnEncoding, ToolSeverity};

const TOOL: &str = "staticcheck";

fn json_fail(tool: &'static str, detail: String) -> ParseError {
    ParseError::Json { detail, tool }
}

#[inline]
pub fn parse_staticcheck(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text =
        core::str::from_utf8(stdout).map_err(|err| ParseError::shape(TOOL, err.to_string()))?;
    let mut findings = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let item: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|err| json_fail(TOOL, err.to_string()))?;
        if !item.is_object() {
            return Err(ParseError::shape(TOOL, "staticcheck line is not an object"));
        }
        let rule = item
            .get("code")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ParseError::shape(TOOL, "finding lacks a code"))?;
        if rule.is_empty() {
            return Err(ParseError::shape(TOOL, "finding carries an empty code"));
        }
        if rule == "compile" {
            let message = item
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("package load failure");
            return Err(ParseError::shape(
                TOOL,
                format!("build failure, not a finding: {message}"),
            ));
        }
        let severity = match item.get("severity").and_then(serde_json::Value::as_str) {
            Some("error") => ToolSeverity::Error,
            Some("warning") => ToolSeverity::Warning,
            Some(other) => {
                return Err(ParseError::shape(
                    TOOL,
                    format!("unknown severity: {other}"),
                ));
            }
            None => return Err(ParseError::shape(TOOL, "finding lacks a severity")),
        };
        let message = item
            .get("message")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ParseError::shape(TOOL, "finding lacks a message"))?;
        if message.is_empty() {
            return Err(ParseError::shape(TOOL, "finding carries an empty message"));
        }
        let located = item.get("location").and_then(|location| {
            let path = location.get("file")?.as_str()?;
            (!path.is_empty()).then(|| (path, json_position(location)))
        });
        let mut found = match located {
            Some((path, start)) => finding(
                TOOL,
                known(TOOL, files, path)?,
                rule.to_owned(),
                message.to_owned(),
                severity,
                start,
                ColumnEncoding::Utf8,
            ),
            None => unplaced(TOOL, files, rule.to_owned(), message.to_owned(), severity)?,
        };
        found.finding.end = item.get("end").map(json_position);
        findings.push(found);
    }
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {} with no findings", code_name(code)),
        ));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Place;

    const DIRTY: &str = "{\"code\": \"SA4017\", \"severity\": \"error\", \"location\": {\"file\": \"go/tests/fixtures/staticcheck/Sample.go\", \"line\": 6, \"column\": 2}, \"end\": {\"file\": \"go/tests/fixtures/staticcheck/Sample.go\", \"line\": 6, \"column\": 31}, \"message\": \"Sprintf doesn't have side effects and its return value is ignored\"}";

    const SECOND: &str = "{\"code\": \"SA4017\", \"severity\": \"error\", \"location\": {\"file\": \"go/tests/fixtures/staticcheck/dep.go\", \"line\": 6, \"column\": 2}, \"end\": {\"file\": \"go/tests/fixtures/staticcheck/dep.go\", \"line\": 6, \"column\": 28}, \"message\": \"Sprintf doesn't have side effects and its return value is ignored\"}";

    const COMPILE: &str = "{\"code\": \"compile\", \"severity\": \"error\", \"location\": {\"file\": \"\", \"line\": 0, \"column\": 0}, \"end\": {\"file\": \"\", \"line\": 0, \"column\": 0}, \"message\": \"found packages app (app.go) and staticcheck (sample_copy.go) in /tmp/sc2/app\"}";

    const UNUSED: &str = "{\"code\": \"U1000\", \"severity\": \"error\", \"location\": {\"file\": \"go/tests/fixtures/staticcheck/Sample.go\", \"line\": 5, \"column\": 6}, \"end\": {\"file\": \"\", \"line\": 0, \"column\": 0}, \"message\": \"func Greet is unused\"}";

    const AFTER_ACCENT: &str = "{\"code\": \"SA4017\", \"severity\": \"error\", \"location\": {\"file\": \"app/main.go\", \"line\": 4, \"column\": 15}, \"end\": {\"file\": \"app/main.go\", \"line\": 4, \"column\": 32}, \"message\": \"Sprintf doesn't have side effects and its return value is ignored\"}";

    const PAST_SCALARS: &str = "{\"code\": \"SA4017\", \"severity\": \"error\", \"location\": {\"file\": \"app/main.go\", \"line\": 1, \"column\": 9}, \"message\": \"Sprintf doesn't have side effects and its return value is ignored\"}";

    #[test]
    fn staticcheck_reports_json_findings() {
        let findings = parse_staticcheck(
            DIRTY.as_bytes(),
            Some(1i32),
            &["go/tests/fixtures/staticcheck/Sample.go"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "go/tests/fixtures/staticcheck/Sample.go");
        assert_eq!(findings[0].finding.rule_id, "SA4017");
        assert_eq!(
            findings[0].finding.message,
            "Sprintf doesn't have side effects and its return value is ignored"
        );
        assert_eq!(findings[0].finding.start.line, 6);
        assert_eq!(findings[0].finding.start.column, 2);
        let end = findings[0].finding.end.expect("end");
        assert_eq!(end.line, 6);
        assert_eq!(end.column, 31);
        let trailed = format!("{DIRTY}\n");
        let retrailed = parse_staticcheck(
            trailed.as_bytes(),
            Some(1i32),
            &["go/tests/fixtures/staticcheck/Sample.go"],
        )
        .expect("parsed");
        assert_eq!(retrailed.len(), 1);
        let clean = parse_staticcheck(
            b"",
            Some(0i32),
            &["go/tests/fixtures/staticcheck/Sample.go"],
        )
        .expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_staticcheck(
                b"",
                Some(1i32),
                &["go/tests/fixtures/staticcheck/Sample.go"]
            )
            .err()
            .is_some()
        );
        assert!(
            parse_staticcheck(DIRTY.as_bytes(), Some(1i32), &["other.go"])
                .err()
                .is_some()
        );
        assert!(parse_staticcheck(b"{}", Some(1i32), &["x"]).err().is_some());
        assert!(parse_staticcheck(b"[]", Some(0i32), &["x"]).err().is_some());
        assert!(
            parse_staticcheck(&[0xff], Some(1i32), &["x"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn staticcheck_reports_each_line_finding() {
        let both = format!("{DIRTY}\n{SECOND}\n");
        let findings = parse_staticcheck(
            both.as_bytes(),
            Some(1i32),
            &[
                "go/tests/fixtures/staticcheck/Sample.go",
                "go/tests/fixtures/staticcheck/dep.go",
            ],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "go/tests/fixtures/staticcheck/Sample.go");
        assert_eq!(findings[1].file, "go/tests/fixtures/staticcheck/dep.go");
    }

    #[test]
    fn staticcheck_rejects_build_failures() {
        let err = parse_staticcheck(COMPILE.as_bytes(), Some(1i32), &["app/app.go"])
            .expect_err("compile is not a finding");
        assert!(err.to_string().contains("build failure"));
        assert!(
            parse_staticcheck(COMPILE.as_bytes(), Some(0i32), &["app/app.go"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn staticcheck_keeps_findings_without_an_end() {
        let findings = parse_staticcheck(
            UNUSED.as_bytes(),
            Some(1i32),
            &["go/tests/fixtures/staticcheck/Sample.go"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "U1000");
        assert!(matches!(
            findings[0].finding.place(),
            Place::Range { end: None, .. }
        ));
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn staticcheck_columns_are_utf8_bytes() {
        let text = "package main\n\nfunc f() {\n\tx := \"\u{e9}\u{e9}\"; fmt.Sprintf(\"hi\")\n}\n";
        let findings = parse_staticcheck(AFTER_ACCENT.as_bytes(), Some(1i32), &["app/main.go"])
            .expect("parsed");
        let placed =
            crate::place_finding(&findings[0].finding, "app/main.go", text).expect("placed");
        let call = "fmt.Sprintf(\"hi\")";
        let start = text.find(call).expect("call") as u64;
        assert_eq!(placed.start_byte, Some(start));
        assert_eq!(placed.end_byte, Some(start + call.len() as u64));
    }

    #[test]
    fn staticcheck_byte_column_past_scalar_width_places() {
        let text = "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\n";
        let findings = parse_staticcheck(PAST_SCALARS.as_bytes(), Some(1i32), &["app/main.go"])
            .expect("parsed");
        let placed =
            crate::place_finding(&findings[0].finding, "app/main.go", text).expect("placed");
        assert_eq!(placed.start_byte, Some(8));
    }
}
