use serde::Deserialize;

use std::path::Path;

use quality_finding::common::{FileFinding, ParseError, code_name, known};
use quality_finding::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const NOT_CHECKED: &str = "not-checked";
const NO_CONFIG: &str = "File ignored because no matching configuration was supplied.";
const IGNORE_PATTERN: &str = "File ignored because of a matching ignore pattern.";

#[derive(Debug, Deserialize)]
struct EslintFile {
    #[serde(rename = "filePath")]
    file_path: String,
    messages: Vec<EslintMessage>,
}

#[derive(Debug, Deserialize)]
struct EslintMessage {
    #[serde(default)]
    column: u64,
    #[serde(rename = "endColumn")]
    end_column: Option<u64>,
    #[serde(rename = "endLine")]
    end_line: Option<u64>,
    fatal: Option<bool>,
    #[serde(default)]
    line: u64,
    message: String,
    #[serde(rename = "ruleId")]
    rule_id: Option<String>,
    severity: u64,
}

impl EslintMessage {
    fn has_no_config(&self) -> bool {
        self.fatal == Some(false) && self.message == NO_CONFIG
    }

    fn is_excluded_by_pattern(&self) -> bool {
        self.fatal == Some(false) && self.message.starts_with(IGNORE_PATTERN)
    }
}

fn not_checked(tool: &'static str, file: &str, config: &str) -> FileFinding {
    let extension = Path::new(file)
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned())
        .unwrap_or_default();
    let fix = if extension == "mdx" {
        ": import `eslint-plugin-mdx` there and add its `flat` config, which has files: [\"**/*.mdx\"]"
    } else {
        ""
    };
    FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: tool.to_owned(),
            rule_id: NOT_CHECKED.to_owned(),
            message: format!(
                "not checked, because {config} has no entry for .{extension} files{fix}"
            ),
            severity: ToolSeverity::Info,
            start: TextPosition { column: 0, line: 0 },
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Utf16,
            related: Vec::new(),
        },
    }
}

fn eslint_severity(tool: &'static str, severity: u64) -> Result<ToolSeverity, ParseError> {
    match severity {
        2 => Ok(ToolSeverity::Error),
        1 => Ok(ToolSeverity::Warning),
        _ => Err(ParseError::Shape {
            detail: format!("unknown severity: {severity}"),
            tool,
        }),
    }
}

#[inline]
pub fn parse_eslint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    config: Option<&str>,
) -> Result<Vec<FileFinding>, ParseError> {
    parse_eslint_json("eslint", false, stdout, code, files, config)
}

#[inline]
pub fn parse_graphql_eslint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_eslint_json("graphql_eslint", true, stdout, code, files, None)
}

fn parse_eslint_json(
    tool: &'static str,
    require_every_file: bool,
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
    config: Option<&str>,
) -> Result<Vec<FileFinding>, ParseError> {
    let reports: Vec<EslintFile> =
        serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool,
        })?;
    if require_every_file {
        for file in files {
            if !reports.iter().any(|report| report.file_path == *file) {
                return Err(ParseError::Shape {
                    detail: format!("no result for {file}"),
                    tool,
                });
            }
        }
    }
    let mut findings = Vec::new();
    for report in &reports {
        let checked = known(tool, files, &report.file_path)?;
        for message in &report.messages {
            if message.message.is_empty() {
                return Err(ParseError::Shape {
                    detail: "message with empty text".to_owned(),
                    tool,
                });
            }
            if let Some(own) = config {
                if message.has_no_config() {
                    findings.push(not_checked(tool, checked, own));
                    continue;
                }
                if message.is_excluded_by_pattern() {
                    continue;
                }
            }
            if message.fatal == Some(false) {
                return Err(ParseError::Shape {
                    detail: format!("ignored file {:?}", report.file_path),
                    tool,
                });
            }
            let start = TextPosition {
                line: message.line,
                column: message.column,
            };
            findings.push(FileFinding {
                file: checked.to_owned(),
                finding: Finding {
                    tool_id: tool.to_owned(),
                    rule_id: message.rule_id.clone().unwrap_or_default(),
                    message: message.message.clone(),
                    severity: eslint_severity(tool, message.severity)?,
                    start,
                    end: Some(TextPosition::reported(message.end_line, message.end_column)),
                    suggestions: Vec::new(),
                    encoding: ColumnEncoding::Utf16,
                    related: Vec::new(),
                },
            });
        }
    }
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} with no messages", code_name(code)),
            tool,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use quality_finding::Place;

    use super::*;

    const ESLINT_DIRTY: &str = r#"[{"filePath":"/s/dirty.js","messages":[{"ruleId":"no-unused-vars","severity":2,"message":"'unusedVar' is assigned a value but never used.","line":1,"column":7,"endLine":1,"endColumn":16}],"errorCount":1,"warningCount":0}]"#;

    const ESLINT_CLEAN: &str =
        r#"[{"filePath":"/s/clean.js","messages":[],"errorCount":0,"warningCount":0}]"#;

    const GRAPHQL_DIRTY: &str = r#"[{"filePath":"/s/api/query.graphql","messages":[{"ruleId":"@graphql-eslint/fields-on-correct-type","severity":2,"message":"Cannot query field \"email\" on type \"User\".","line":3,"column":5,"endLine":3,"endColumn":10}],"errorCount":1,"warningCount":0}]"#;

    const GRAPHQL_CLEAN: &str =
        r#"[{"filePath":"/s/api/query.graphql","messages":[],"errorCount":0,"warningCount":0}]"#;

    #[test]
    fn eslint_reports_rules_with_extents() {
        let findings = parse_eslint(ESLINT_DIRTY.as_bytes(), Some(1i32), &["/s/dirty.js"], None)
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "no-unused-vars");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        let end = findings[0].finding.end.expect("extent");
        assert_eq!((end.line, end.column), (1, 16));
        let clean = parse_eslint(ESLINT_CLEAN.as_bytes(), Some(0i32), &["/s/clean.js"], None)
            .expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_eslint(ESLINT_CLEAN.as_bytes(), Some(1i32), &["/s/clean.js"], None)
                .err()
                .is_some()
        );
        let fatal_null = r#"[{"filePath":"/s/broken.js","messages":[{"ruleId":null,"fatal":true,"severity":2,"message":"Parsing error: Unexpected token","line":2,"column":1}],"errorCount":1}]"#;
        let fatal_findings =
            parse_eslint(fatal_null.as_bytes(), Some(1i32), &["/s/broken.js"], None)
                .expect("parsed");
        assert_eq!(fatal_findings[0].finding.rule_id, "");
        let ignored = r#"[{"filePath":"/s/a.js","messages":[{"ruleId":null,"fatal":false,"severity":1,"message":"File ignored because outside of base path.","line":1,"column":1}],"warningCount":1}]"#;
        let ignored_err =
            parse_eslint(ignored.as_bytes(), Some(0i32), &["/s/a.js"], None).expect_err("ignored");
        assert!(ignored_err.to_string().contains("ignored file"));
        let unmatched = r#"[{"filePath":"/s/App.vue","messages":[{"ruleId":null,"fatal":false,"severity":1,"message":"File ignored because no matching configuration was supplied."}],"warningCount":1}]"#;
        let unmatched_err = parse_eslint(unmatched.as_bytes(), Some(0i32), &["/s/App.vue"], None)
            .expect_err("unmatched");
        assert!(unmatched_err.to_string().contains("ignored file"));
        let bad_sev = ESLINT_DIRTY.replace("\"severity\":2", "\"severity\":3");
        assert!(
            parse_eslint(bad_sev.as_bytes(), Some(1i32), &["/s/dirty.js"], None)
                .err()
                .is_some()
        );
        let warning = ESLINT_DIRTY.replace("\"severity\":2", "\"severity\":1");
        let warning_findings =
            parse_eslint(warning.as_bytes(), Some(1i32), &["/s/dirty.js"], None).expect("parsed");
        assert_eq!(warning_findings[0].finding.severity, ToolSeverity::Warning);
        let empty_message = ESLINT_DIRTY.replace(
            "\"message\":\"'unusedVar' is assigned a value but never used.\"",
            "\"message\":\"\"",
        );
        assert!(
            parse_eslint(empty_message.as_bytes(), Some(1i32), &["/s/dirty.js"], None)
                .err()
                .is_some()
        );
        assert!(
            parse_eslint(b"not json", Some(1i32), &["/s/dirty.js"], None)
                .err()
                .is_some()
        );
    }

    #[test]
    fn eslint_reports_messages_without_a_rule_or_a_full_position() {
        let at = |line, column| Place::Range {
            end: None,
            start: TextPosition { column, line },
        };
        for (message, expected) in [
            (
                r#"{"ruleId":null,"message":"Unused eslint-disable directive (no problems were reported from 'no-console').","line":4,"column":1,"severity":2}"#,
                at(4, 1),
            ),
            (
                r#"{"ruleId":null,"fatal":true,"severity":2,"message":"Parsing error: Declaration or statement expected.","line":3,"column":0}"#,
                at(3, 1),
            ),
            (
                r#"{"ruleId":null,"fatal":true,"severity":2,"message":"Parsing error: Maximum call stack size exceeded"}"#,
                Place::File,
            ),
            (
                r#"{"ruleId":null,"fatal":true,"severity":2,"message":"Parsing error: Unexpected token","line":0,"column":7}"#,
                Place::File,
            ),
        ] {
            let report = format!(r#"[{{"filePath":"/s/a.ts","messages":[{message}]}}]"#);
            let findings =
                parse_eslint(report.as_bytes(), Some(1i32), &["/s/a.ts"], None).expect("parsed");
            assert_eq!(findings.len(), 1, "{message}");
            let finding = &findings[0].finding;
            assert_eq!(finding.place(), expected);
            assert_eq!(finding.rule_id, "");
            assert_eq!(finding.severity, ToolSeverity::Error);
            assert!(message.contains(&finding.message), "{}", finding.message);
        }
    }

    #[test]
    fn a_file_that_the_own_config_does_not_cover_is_a_note() {
        let report = |file: &str, message: &str| {
            format!(
                r#"[{{"filePath":"{file}","messages":[{{"ruleId":null,"fatal":false,"severity":1,"message":"{message}"}}],"warningCount":1}}]"#
            )
        };
        let parse = |file: &str, message: &str, config| {
            parse_eslint(
                report(file, message).as_bytes(),
                Some(0i32),
                &[file],
                config,
            )
        };
        let own = Some("site/eslint.config.mjs");
        let found = parse("/s/a.mdx", NO_CONFIG, own).expect("a note");
        assert_eq!(found.len(), 1);
        let note = &found[0].finding;
        assert_eq!(
            (note.rule_id.as_str(), note.severity, note.place()),
            ("not-checked", ToolSeverity::Info, Place::File)
        );
        assert!(
            note.message.contains("site/eslint.config.mjs"),
            "{}",
            note.message
        );
        let vue = parse("/s/a.vue", NO_CONFIG, own).expect("a note");
        assert_eq!(vue[0].finding.rule_id, "not-checked");
        assert!(vue[0].finding.message.contains(".vue files"));
        let excluded = "File ignored because of a matching ignore pattern. Use --no-ignore.";
        let skipped = parse("/s/a.ts", excluded, own).expect("clean");
        assert!(skipped.is_empty(), "{skipped:?}");
        for (file, message, config) in [
            ("/s/a.mdx", NO_CONFIG, None),
            ("/s/a.ts", excluded, None),
            (
                "/s/a.mdx",
                "File ignored because outside of base path.",
                own,
            ),
        ] {
            let error = parse(file, message, config).expect_err(file);
            assert!(error.to_string().contains("ignored file"), "{error}");
        }
    }

    #[test]
    fn eslint_columns_are_utf16_after_astral_characters() {
        let source = "const s = \"\u{1f600}\"; missing();\n";
        let report = r#"[{"filePath":"/s/a.js","messages":[{"ruleId":"no-undef","severity":2,"message":"'missing' is not defined.","line":1,"column":17,"endLine":1,"endColumn":24}]}]"#;
        let findings =
            parse_eslint(report.as_bytes(), Some(1i32), &["/s/a.js"], None).expect("parsed");
        let placed =
            quality_adapter::place_finding(&findings[0].finding, "a.js", source).expect("placed");
        assert_eq!((placed.start_byte, placed.end_byte), (Some(18), Some(25)));
        let at_end = r#"[{"filePath":"/s/a.js","messages":[{"ruleId":"no-undef","severity":2,"message":"m","line":1,"column":17,"endLine":1,"endColumn":27}]}]"#;
        let at_end_findings =
            parse_eslint(at_end.as_bytes(), Some(1i32), &["/s/a.js"], None).expect("parsed");
        let at_end_placed =
            quality_adapter::place_finding(&at_end_findings[0].finding, "a.js", source)
                .expect("placed");
        assert_eq!(at_end_placed.end_byte, Some(28));
    }

    #[test]
    fn graphql_eslint_reports_clean_and_dirty_files() {
        let files = ["/s/api/query.graphql"];
        let clean =
            parse_graphql_eslint(GRAPHQL_CLEAN.as_bytes(), Some(0i32), &files).expect("clean");
        assert!(clean.is_empty(), "{clean:?}");
        let findings =
            parse_graphql_eslint(GRAPHQL_DIRTY.as_bytes(), Some(1i32), &files).expect("dirty");
        assert_eq!(findings.len(), 1);
        let found = &findings[0];
        assert_eq!(found.file, "/s/api/query.graphql");
        assert_eq!(found.finding.tool_id, "graphql_eslint");
        assert_eq!(
            found.finding.rule_id,
            "@graphql-eslint/fields-on-correct-type"
        );
        assert_eq!(
            (found.finding.start.line, found.finding.start.column),
            (3, 5)
        );
        assert_eq!(found.finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn graphql_eslint_reports_fatal_syntax_errors() {
        let fatal = r#"[{"filePath":"/s/api/bad.graphql","messages":[{"ruleId":null,"fatal":true,"severity":2,"message":"Parsing error: [graphql-eslint] Syntax Error: Expected Name, found \"{\".","line":2,"column":15}],"errorCount":1}]"#;
        let findings = parse_graphql_eslint(fatal.as_bytes(), Some(1i32), &["/s/api/bad.graphql"])
            .expect("fatal");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "");
        assert_eq!(findings[0].finding.tool_id, "graphql_eslint");
    }

    #[test]
    fn graphql_eslint_failures_are_errors_not_clean() {
        let files = ["/s/api/query.graphql", "/s/api/other.graphql"];
        let err = parse_graphql_eslint(GRAPHQL_CLEAN.as_bytes(), Some(0i32), &files)
            .expect_err("missing file");
        assert!(
            err.to_string()
                .contains("no result for /s/api/other.graphql")
        );
        assert!(
            parse_graphql_eslint(b"not json", Some(1i32), &files[..1])
                .err()
                .is_some()
        );
        assert!(
            parse_graphql_eslint(b"", Some(2i32), &files[..1])
                .err()
                .is_some()
        );
        assert!(
            parse_graphql_eslint(GRAPHQL_CLEAN.as_bytes(), Some(1i32), &files[..1])
                .err()
                .is_some()
        );
        let ignored = r#"[{"filePath":"/s/api/query.graphql","messages":[{"ruleId":null,"fatal":false,"severity":1,"message":"File ignored because no matching configuration was supplied.","line":1,"column":1}],"warningCount":1}]"#;
        assert!(
            parse_graphql_eslint(ignored.as_bytes(), Some(0i32), &files[..1])
                .err()
                .is_some()
        );
        let stranger = GRAPHQL_DIRTY.replace("/s/api/query.graphql", "/s/elsewhere.graphql");
        assert!(
            parse_graphql_eslint(stranger.as_bytes(), Some(1i32), &files[..1])
                .err()
                .is_some()
        );
    }

    #[test]
    fn eslint_still_tolerates_files_missing_from_the_report() {
        let findings = parse_eslint(
            ESLINT_CLEAN.as_bytes(),
            Some(0i32),
            &["/s/clean.js", "/s/b.js"],
            None,
        )
        .expect("eslint keeps its contract");
        assert!(findings.is_empty(), "{findings:?}");
        let dirty = parse_eslint(ESLINT_DIRTY.as_bytes(), Some(1i32), &["/s/dirty.js"], None)
            .expect("dirty");
        assert_eq!(dirty[0].finding.tool_id, "eslint");
    }
}
