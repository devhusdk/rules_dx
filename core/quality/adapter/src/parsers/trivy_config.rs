use super::common::{FileFinding, ParseError, as_text, code_name, known_spelled, point};
use crate::{ColumnEncoding, Finding, RelatedLocation, TextPosition, ToolSeverity};

const TOOL: &str = "trivy_config";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    pub calls: Vec<RelatedLocation>,
    pub found: FileFinding,
}

fn text<'input>(value: &'input serde_json::Value, key: &str) -> Result<&'input str, ParseError> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| ParseError::shape(TOOL, format!("missing {key}")))
}

fn span(place: Option<&serde_json::Value>) -> (TextPosition, Option<TextPosition>) {
    let line = |key: &str| {
        place
            .and_then(|place| place.get(key))
            .and_then(serde_json::Value::as_u64)
            .filter(|line| *line > 0)
    };
    let first = line("StartLine").unwrap_or(1);
    let (start, _) = point(first, 1);
    let end = line("EndLine")
        .filter(|last| *last > first)
        .map(|last| TextPosition {
            line: last,
            column: 1,
        });
    (start, end)
}

fn module_calls(cause: Option<&serde_json::Value>) -> Result<Vec<RelatedLocation>, ParseError> {
    let mut calls = Vec::new();
    let occurrences = cause
        .and_then(|cause| cause.get("Occurrences"))
        .and_then(serde_json::Value::as_array);
    for occurrence in occurrences.into_iter().flatten() {
        if text(occurrence, "Resource")?.starts_with("module.") {
            let (start, end) = span(occurrence.get("Location"));
            calls.push(RelatedLocation {
                end,
                file: text(occurrence, "Filename")?.to_owned(),
                start,
            });
        }
    }
    Ok(calls)
}

#[inline]
pub fn parse_trivy_config(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_trivy_report(stdout, stderr, code)?
        .into_iter()
        .map(|Reported { mut found, .. }| {
            known_spelled(TOOL, files, &found.file)?.clone_into(&mut found.file);
            Ok(found)
        })
        .collect()
}

#[inline]
pub fn parse_trivy_report(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
) -> Result<Vec<Reported>, ParseError> {
    if code != Some(0i32) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {}: {}",
                code_name(code),
                String::from_utf8_lossy(stderr).trim()
            ),
        ));
    }
    let report: serde_json::Value =
        serde_json::from_str(as_text(TOOL, stdout)?.trim()).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
    let results = match report.get("Results") {
        None | Some(&serde_json::Value::Null) => return Ok(Vec::new()),
        Some(results) => results
            .as_array()
            .ok_or_else(|| ParseError::shape(TOOL, "Results is not an array"))?,
    };
    let mut findings = Vec::new();
    for result in results {
        let target = text(result, "Target")?;
        let misconfigurations = match result.get("Misconfigurations") {
            None | Some(&serde_json::Value::Null) => continue,
            Some(list) => list
                .as_array()
                .ok_or_else(|| ParseError::shape(TOOL, "Misconfigurations is not an array"))?,
        };
        for entry in misconfigurations {
            let severity = match text(entry, "Severity")? {
                "CRITICAL" | "HIGH" => ToolSeverity::Error,
                "MEDIUM" => ToolSeverity::Warning,
                "LOW" | "UNKNOWN" => ToolSeverity::Info,
                other => {
                    return Err(ParseError::shape(
                        TOOL,
                        format!("unknown severity {other:?}"),
                    ));
                }
            };
            let cause = entry.get("CauseMetadata");
            let (start, end) = span(cause);
            findings.push(Reported {
                calls: module_calls(cause)?,
                found: FileFinding {
                    file: target.to_owned(),
                    finding: Finding {
                        tool_id: TOOL.to_owned(),
                        rule_id: text(entry, "ID")?.to_owned(),
                        message: text(entry, "Title")?.trim().to_owned(),
                        severity,
                        start,
                        end,
                        suggestions: Vec::new(),
                        encoding: ColumnEncoding::Scalars,
                        related: Vec::new(),
                    },
                },
            });
        }
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = r#"{"SchemaVersion":2,"Results":[{"Target":"Dockerfile","Class":"config","Type":"dockerfile","MisconfSummary":{"Successes":0,"Failures":2},"Misconfigurations":[{"ID":"DS-0002","Title":"Image user should not be 'root'","Severity":"HIGH","CauseMetadata":{"StartLine":1,"EndLine":3}},{"ID":"DS-0026","Title":"No HEALTHCHECK defined","Severity":"LOW","CauseMetadata":{}}]}]}"#;

    #[test]
    fn a_clean_run_has_no_results() {
        let clean = parse_trivy_config(b"{\"SchemaVersion\":2}", b"", Some(0i32), &["Dockerfile"])
            .expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        let passing = br#"{"Results":[{"Target":"Dockerfile","Misconfigurations":null}]}"#;
        let actual = parse_trivy_config(passing, b"", Some(0i32), &["Dockerfile"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn misconfigurations_become_findings_with_mapped_severity() {
        let findings =
            parse_trivy_config(DIRTY.as_bytes(), b"", Some(0i32), &["Dockerfile"]).expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "Dockerfile");
        assert_eq!(findings[0].finding.tool_id, "trivy_config");
        assert_eq!(findings[0].finding.rule_id, "DS-0002");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(findings[0].finding.start.line, 1);
        assert_eq!(findings[0].finding.end.map(|end| end.line), Some(3));
        assert_eq!(findings[1].finding.severity, ToolSeverity::Info);
        assert_eq!(findings[1].finding.start.line, 1);
        assert!(findings[1].finding.end.is_none());
    }

    #[test]
    fn medium_is_a_warning() {
        let medium = DIRTY.replace("HIGH", "MEDIUM");
        let findings = parse_trivy_config(medium.as_bytes(), b"", Some(0i32), &["Dockerfile"])
            .expect("parsed");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn a_finding_in_a_called_module_carries_its_module_calls() {
        let report = br#"{"Results":[{"Target":"../bucket/main.tf","Misconfigurations":[{"ID":"AWS-0092","Title":"Public ACL","Severity":"HIGH","CauseMetadata":{"Resource":"module.site","StartLine":5,"EndLine":5,"Occurrences":[{"Resource":"aws_s3_bucket_acl.b","Filename":"../bucket/main.tf","Location":{"StartLine":3,"EndLine":6}},{"Resource":"module.site","Filename":"main.tf","Location":{"StartLine":2,"EndLine":4}}]}}]}]}"#;
        let findings = parse_trivy_report(report, b"", Some(0i32)).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].found.file, "../bucket/main.tf");
        assert_eq!(findings[0].found.finding.start.line, 5);
        assert_eq!(
            findings[0].calls,
            [RelatedLocation {
                end: Some(TextPosition { line: 4, column: 1 }),
                file: "main.tf".to_owned(),
                start: TextPosition { line: 2, column: 1 },
            }]
        );
    }

    #[test]
    fn unknown_files_severities_and_exits_are_errors() {
        assert!(
            parse_trivy_config(DIRTY.as_bytes(), b"", Some(0i32), &["other"])
                .err()
                .is_some()
        );
        let odd = DIRTY.replace("HIGH", "SEVERE");
        assert!(
            parse_trivy_config(odd.as_bytes(), b"", Some(0i32), &["Dockerfile"])
                .err()
                .is_some()
        );
        assert!(
            parse_trivy_config(b"", b"boom", Some(1i32), &["Dockerfile"])
                .err()
                .is_some()
        );
        assert!(
            parse_trivy_config(b"not json", b"", Some(0i32), &["Dockerfile"])
                .err()
                .is_some()
        );
    }
}
