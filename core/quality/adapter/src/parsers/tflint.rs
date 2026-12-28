use super::common::{FileFinding, ParseError, as_text, code_name, json_position, known_spelled};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "tflint";
const PLUGIN_ADVICE: &str = "; dx has only the terraform plugin built into tflint, so remove other `plugin` blocks from the config, and `version` and `source` from `plugin \"terraform\"`";

fn severity(value: &serde_json::Value) -> Result<ToolSeverity, ParseError> {
    match value.as_str() {
        Some("error") => Ok(ToolSeverity::Error),
        Some("warning") => Ok(ToolSeverity::Warning),
        Some("info" | "notice") => Ok(ToolSeverity::Info),
        other => Err(ParseError::shape(
            TOOL,
            format!("unknown severity {other:?}"),
        )),
    }
}

struct Located<'input> {
    end: Option<TextPosition>,
    file: &'input str,
    message: String,
    start: TextPosition,
}

fn located<'input>(
    files: &[&'input str],
    range: &serde_json::Value,
    message: &str,
) -> Result<Located<'input>, ParseError> {
    let name = range
        .get("filename")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ParseError::shape(TOOL, "range without filename"))?;
    let file = known_spelled(TOOL, files, name)?;
    let message = message.replace(name, &dx_path_core::posix_str(name));
    let start = range.get("start").map_or(TextPosition::FILE, json_position);
    let end = range.get("end").map(json_position);
    Ok(Located {
        end,
        file,
        message,
        start,
    })
}

fn finding(at: Located<'_>, rule_id: &str, severity: ToolSeverity) -> FileFinding {
    FileFinding {
        file: at.file.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule_id.to_owned(),
            message: at.message,
            severity,
            start: at.start,
            end: at.end,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    }
}

#[inline]
pub fn parse_tflint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if !matches!(code, Some(0..=2)) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {}: {}", code_name(code), preview(stdout)),
        ));
    }
    let report: serde_json::Value =
        serde_json::from_str(as_text(TOOL, stdout)?.trim()).map_err(|err| ParseError::Json {
            detail: format!("stdout must be one JSON object ({err})"),
            tool: TOOL,
        })?;
    let issues = report
        .get("issues")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| ParseError::shape(TOOL, "missing issues"))?;
    let errors = report
        .get("errors")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| ParseError::shape(TOOL, "missing errors"))?;
    let mut findings = Vec::with_capacity(issues.len() + errors.len());
    for issue in issues {
        let rule = issue
            .get("rule")
            .ok_or_else(|| ParseError::shape(TOOL, "issue without rule"))?;
        let name = rule
            .get("name")
            .and_then(serde_json::Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| ParseError::shape(TOOL, "issue without rule name"))?;
        let message = issue
            .get("message")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ParseError::shape(TOOL, "issue without message"))?;
        let range = issue
            .get("range")
            .ok_or_else(|| ParseError::shape(TOOL, "issue without range"))?;
        findings.push(finding(
            located(files, range, message)?,
            name,
            severity(rule.get("severity").unwrap_or(&serde_json::Value::Null))?,
        ));
    }
    for error in errors {
        let summary = error
            .get("summary")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let message = error
            .get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let text = match (summary.is_empty(), message.is_empty()) {
            (false, false) => format!("{summary}: {message}"),
            (false, true) => summary.to_owned(),
            _ => message.to_owned(),
        };
        let source = error
            .get("range")
            .and_then(|range| Some((range, range.get("filename")?.as_str()?)))
            .filter(|&(_, name)| known_spelled(TOOL, files, name).is_ok());
        let Some((range, _)) = source else {
            let advice = if text.starts_with("Failed to initialize plugins") {
                PLUGIN_ADVICE
            } else {
                ""
            };
            return Err(ParseError::shape(
                TOOL,
                format!(
                    "tflint failed: {}{advice}",
                    text.chars().take(300).collect::<String>()
                ),
            ));
        };
        findings.push(finding(
            located(files, range, &text)?,
            "tflint-diagnostic",
            severity(error.get("severity").unwrap_or(&serde_json::Value::Null))?,
        ));
    }
    match code {
        Some(0) if !errors.is_empty() => Err(ParseError::shape(TOOL, "exit 0 with errors")),
        Some(1) if errors.is_empty() => Err(ParseError::shape(
            TOOL,
            "exit 1 without an error in the report",
        )),
        Some(2) if issues.is_empty() => Err(ParseError::shape(
            TOOL,
            "exit 2 without an issue in the report",
        )),
        _ => Ok(findings),
    }
}

fn preview(stdout: &[u8]) -> String {
    String::from_utf8_lossy(stdout)
        .trim()
        .chars()
        .take(200)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &[&str] = &["infra/a/main.tf", "infra/a/vars.tf"];
    const ISSUE: &str = r#"{"rule":{"name":"terraform_typed_variables","severity":"warning","link":"x"},"message":"`z` variable has no type","range":{"filename":"infra/a/vars.tf","start":{"line":3,"column":1},"end":{"line":3,"column":13}},"callers":[],"fixable":false,"fixed":false}"#;

    #[test]
    fn clean_run_is_clean() {
        let out = br#"{"issues":[],"errors":[]}"#;
        let actual = parse_tflint(out, Some(0i32), FILES).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn issues_map_rule_severity_and_span() {
        let out = format!(r#"{{"issues":[{ISSUE}],"errors":[]}}"#);
        let found = parse_tflint(out.as_bytes(), Some(2i32), FILES).expect("issues");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "infra/a/vars.tf");
        assert_eq!(found[0].finding.rule_id, "terraform_typed_variables");
        assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(found[0].finding.start.line, 3);
        assert_eq!(found[0].finding.end.map(|end| end.column), Some(13));
    }

    #[test]
    fn info_and_error_severities_map() {
        for (raw, want) in [("info", ToolSeverity::Info), ("error", ToolSeverity::Error)] {
            let issue = ISSUE.replace("warning", raw);
            let out = format!(r#"{{"issues":[{issue}],"errors":[]}}"#);
            let found = parse_tflint(out.as_bytes(), Some(2i32), FILES).expect("issues");
            assert_eq!(found[0].finding.severity, want);
        }
    }

    #[test]
    fn hcl_diagnostics_are_errors_on_their_file() {
        let out = br#"{"issues":[],"errors":[{"summary":"Unclosed configuration block","message":"no closing brace","severity":"error","range":{"filename":"infra/a/main.tf","start":{"line":1,"column":18},"end":{"line":1,"column":19}}}]}"#;
        let found = parse_tflint(out, Some(1i32), FILES).expect("diagnostic");
        assert_eq!(found[0].file, "infra/a/main.tf");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert!(found[0].finding.message.contains("Unclosed"));
    }

    #[test]
    fn rangeless_errors_fail_the_run() {
        let out = br#"{"issues":[],"errors":[{"message":"Failed to initialize plugins; Plugin \"aws\" not found. Did you run \"tflint --init\"?","severity":"error"}]}"#;
        let err = parse_tflint(out, Some(1i32), FILES).expect_err("never clean");
        assert!(err.to_string().contains("tflint --init"), "{err}");
        assert!(
            err.to_string().contains("remove other `plugin` blocks"),
            "{err}"
        );
    }

    #[test]
    fn an_error_outside_the_checked_files_fails_the_run_with_its_text() {
        for name in ["", "/s/.tflint.hcl"] {
            let out = format!(
                r#"{{"issues":[],"errors":[{{"summary":"Failed to read file","message":"no x.tfvars","severity":"error","range":{{"filename":"{name}","start":{{"line":0,"column":0}},"end":{{"line":0,"column":0}}}}}}]}}"#
            );
            let err = parse_tflint(out.as_bytes(), Some(1i32), FILES).expect_err("never clean");
            assert!(
                err.to_string()
                    .contains("tflint failed: Failed to read file: no x.tfvars"),
                "{err}"
            );
        }
    }

    #[test]
    fn fails_closed_on_odd_output() {
        let ok = br#"{"issues":[],"errors":[]}"#;
        assert!(parse_tflint(ok, Some(1i32), FILES).err().is_some());
        assert!(parse_tflint(ok, Some(2i32), FILES).err().is_some());
        assert!(parse_tflint(ok, Some(3i32), FILES).err().is_some());
        assert!(parse_tflint(ok, None, FILES).err().is_some());
        assert!(parse_tflint(b"", Some(0i32), FILES).err().is_some());
        assert!(parse_tflint(b"not json", Some(0i32), FILES).err().is_some());
        assert!(parse_tflint(b"[]", Some(0i32), FILES).err().is_some());
        assert!(parse_tflint(&[0xff], Some(0i32), FILES).err().is_some());
        assert!(
            parse_tflint(br#"{"issues":[]}"#, Some(0i32), FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn rejects_unknown_files() {
        let out = format!(r#"{{"issues":[{ISSUE}],"errors":[]}}"#);
        let err = parse_tflint(out.as_bytes(), Some(2i32), &["other.tf"]).expect_err("unknown");
        assert!(matches!(err, ParseError::UnknownFile { .. }), "{err}");
    }
}
