//! Parser for biome output.

use serde::Deserialize;

use quality_finding::common::{FileFinding, ParseError, code_name, known_native, unformatted_at};
use quality_finding::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

#[derive(Debug, Deserialize)]
struct BiomeReport {
    command: String,
    diagnostics: Vec<BiomeDiagnostic>,
}

#[derive(Debug, Deserialize)]
struct BiomeDiagnostic {
    category: String,
    location: BiomeLocation,
    message: String,
    severity: String,
}

#[derive(Debug, Deserialize)]
struct BiomeLocation {
    end: BiomePosition,
    path: String,
    start: BiomePosition,
}

#[derive(Debug, Deserialize)]
struct BiomePosition {
    column: u64,
    line: u64,
}

fn biome_severity(level: &str) -> Result<ToolSeverity, ParseError> {
    match level {
        "error" => Ok(ToolSeverity::Error),
        "warning" => Ok(ToolSeverity::Warning),
        "info" => Ok(ToolSeverity::Info),
        _ => Err(ParseError::Shape {
            detail: format!("unknown severity: {level}"),
            tool: "biome",
        }),
    }
}

fn biome_position(
    tool: &'static str,
    what: &str,
    position: &BiomePosition,
) -> Result<TextPosition, ParseError> {
    if position.line < 1 || position.column < 1 {
        return Err(ParseError::Shape {
            detail: format!("bad {what} position {}:{}", position.line, position.column),
            tool,
        });
    }
    Ok(TextPosition {
        line: position.line,
        column: position.column,
    })
}

fn lenient_position(position: &BiomePosition) -> TextPosition {
    TextPosition {
        line: position.line.max(1),
        column: position.column.max(1),
    }
}

/// Parses biome lint.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_biome_lint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "biome";
    let report: BiomeReport = serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    if report.command != "lint" {
        return Err(ParseError::Shape {
            detail: format!("unexpected command {:?}", report.command),
            tool: TOOL,
        });
    }
    let mut findings = Vec::with_capacity(report.diagnostics.len());
    for diagnostic in &report.diagnostics {
        let checked = known_native(TOOL, files, &diagnostic.location.path)?;
        if diagnostic.category.is_empty() || diagnostic.message.is_empty() {
            return Err(ParseError::Shape {
                detail: "diagnostic with an empty category or message".to_owned(),
                tool: TOOL,
            });
        }
        let start = biome_position(TOOL, "start", &diagnostic.location.start)?;
        let end = biome_position(TOOL, "end", &diagnostic.location.end)?;
        findings.push(FileFinding {
            file: checked.to_owned(),
            finding: Finding {
                tool_id: TOOL.to_owned(),
                rule_id: diagnostic.category.clone(),
                message: diagnostic.message.clone(),
                severity: biome_severity(&diagnostic.severity)?,
                start,
                end: Some(end),
                suggestions: Vec::new(),
                encoding: ColumnEncoding::Scalars,
                related: Vec::new(),
            },
        });
    }
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} with an empty diagnostics array", code_name(code)),
            tool: TOOL,
        });
    }
    Ok(findings)
}

/// Parses biome format.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_biome_format(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "biome_format";
    const REGISTRY: &str = "biome";
    let report: BiomeReport = serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    if report.command != "format" {
        return Err(ParseError::Shape {
            detail: format!("unexpected command {:?}", report.command),
            tool: TOOL,
        });
    }
    let mut findings = Vec::with_capacity(report.diagnostics.len());
    for diagnostic in &report.diagnostics {
        if diagnostic.category == "parse" {
            findings.push(FileFinding {
                file: known_native(TOOL, files, &diagnostic.location.path)?.to_owned(),
                finding: Finding {
                    tool_id: REGISTRY.to_owned(),
                    rule_id: diagnostic.category.clone(),
                    message: diagnostic.message.clone(),
                    severity: biome_severity(&diagnostic.severity)?,
                    start: lenient_position(&diagnostic.location.start),
                    end: Some(lenient_position(&diagnostic.location.end)),
                    suggestions: Vec::new(),
                    encoding: ColumnEncoding::Scalars,
                    related: Vec::new(),
                },
            });
            continue;
        }
        if diagnostic.category != "format" {
            return Err(ParseError::Shape {
                detail: format!("unexpected category {:?}", diagnostic.category),
                tool: TOOL,
            });
        }
        let zero = diagnostic.location.start.line == 0
            && diagnostic.location.start.column == 0
            && diagnostic.location.end.line == 0
            && diagnostic.location.end.column == 0;
        if !zero {
            return Err(ParseError::Shape {
                detail: "format diagnostic outside 0:0".to_owned(),
                tool: TOOL,
            });
        }
        let checked = known_native(TOOL, files, &diagnostic.location.path)?;
        findings.push(unformatted_at(
            REGISTRY,
            checked,
            1,
            1,
            ColumnEncoding::Scalars,
        ));
    }
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} with an empty diagnostics array", code_name(code)),
            tool: TOOL,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const BIOME_LINT_DIRTY: &str = r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[{"severity":"warning","message":"This variable unusedVar is unused.","category":"lint/correctness/noUnusedVariables","location":{"path":"/s/dirty.js","start":{"line":1,"column":7},"end":{"line":1,"column":16}},"advices":[]}],"command":"lint"}"#;

    const BIOME_LINT_CLEAN: &str =
        r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[],"command":"lint"}"#;

    const BIOME_FMT_DIRTY: &str = r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[{"severity":"error","message":"Formatter would have printed the following content:","category":"format","location":{"path":"/s/fmt.js","start":{"line":0,"column":0},"end":{"line":0,"column":0}},"advices":[]}],"command":"format"}"#;

    #[test]
    fn biome_lint_reports_categories() {
        let findings = parse_biome_lint(BIOME_LINT_DIRTY.as_bytes(), Some(1i32), &["/s/dirty.js"])
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/dirty.js");
        assert_eq!(findings[0].finding.tool_id, "biome");
        assert_eq!(
            findings[0].finding.rule_id,
            "lint/correctness/noUnusedVariables"
        );
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(
            (
                findings[0].finding.start.line,
                findings[0].finding.start.column
            ),
            (1, 7)
        );
        let clean = parse_biome_lint(BIOME_LINT_CLEAN.as_bytes(), Some(0i32), &["/s/clean.js"])
            .expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_biome_lint(BIOME_LINT_CLEAN.as_bytes(), Some(1i32), &["/s/clean.js"])
                .err()
                .is_some()
        );
        assert!(
            parse_biome_lint(b"not json", Some(1i32), &["/s/dirty.js"])
                .err()
                .is_some()
        );
        let wrong_command =
            BIOME_LINT_DIRTY.replace("\"command\":\"lint\"", "\"command\":\"format\"");
        assert!(
            parse_biome_lint(wrong_command.as_bytes(), Some(1i32), &["/s/dirty.js"])
                .err()
                .is_some()
        );
        let zero_pos = BIOME_LINT_DIRTY.replace(
            "\"start\":{\"line\":1,\"column\":7}",
            "\"start\":{\"line\":0,\"column\":0}",
        );
        assert!(
            parse_biome_lint(zero_pos.as_bytes(), Some(1i32), &["/s/dirty.js"])
                .err()
                .is_some()
        );
        let unknown_sev =
            BIOME_LINT_DIRTY.replace("\"severity\":\"warning\"", "\"severity\":\"hint\"");
        assert!(
            parse_biome_lint(unknown_sev.as_bytes(), Some(1i32), &["/s/dirty.js"])
                .err()
                .is_some()
        );
        let empty_category = BIOME_LINT_DIRTY.replace(
            "\"category\":\"lint/correctness/noUnusedVariables\"",
            "\"category\":\"\"",
        );
        assert!(
            parse_biome_lint(empty_category.as_bytes(), Some(1i32), &["/s/dirty.js"])
                .err()
                .is_some()
        );
        let empty_message = BIOME_LINT_DIRTY.replace(
            "\"message\":\"This variable unusedVar is unused.\"",
            "\"message\":\"\"",
        );
        assert!(
            parse_biome_lint(empty_message.as_bytes(), Some(1i32), &["/s/dirty.js"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn biome_format_normalizes_to_file_findings() {
        let findings = parse_biome_format(BIOME_FMT_DIRTY.as_bytes(), Some(1i32), &["/s/fmt.js"])
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.tool_id, "biome");
        assert_eq!(findings[0].finding.rule_id, "");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        let clean = r#"{"summary":{},"diagnostics":[],"command":"format"}"#;
        let actual =
            parse_biome_format(clean.as_bytes(), Some(0i32), &["/s/c.js"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(
            parse_biome_format(clean.as_bytes(), Some(1i32), &["/s/c.js"])
                .err()
                .is_some()
        );
        assert!(
            parse_biome_format(b"not json", Some(1i32), &["/s/fmt.js"])
                .err()
                .is_some()
        );
        let wrong_cat = BIOME_FMT_DIRTY.replace(
            "\"category\":\"format\"",
            "\"category\":\"lint/style/noFoo\"",
        );
        assert!(
            parse_biome_format(wrong_cat.as_bytes(), Some(1i32), &["/s/fmt.js"])
                .err()
                .is_some()
        );
        let wrong_command =
            BIOME_FMT_DIRTY.replace("\"command\":\"format\"", "\"command\":\"lint\"");
        assert!(
            parse_biome_format(wrong_command.as_bytes(), Some(1i32), &["/s/fmt.js"])
                .err()
                .is_some()
        );
        let nonzero_pos = BIOME_FMT_DIRTY.replacen(
            "\"start\":{\"line\":0,\"column\":0}",
            "\"start\":{\"line\":1,\"column\":1}",
            1,
        );
        assert!(
            parse_biome_format(nonzero_pos.as_bytes(), Some(1i32), &["/s/fmt.js"])
                .err()
                .is_some()
        );
    }

    fn schema_version(config: &str) -> String {
        let value: serde_json::Value = serde_json::from_str(config).expect("biome config json");
        let url = value["$schema"].as_str().expect("$schema");
        url.strip_prefix("https://biomejs.dev/schemas/")
            .and_then(|rest| rest.strip_suffix("/schema.json"))
            .expect("biome schema url")
            .to_owned()
    }

    fn read_env_file(name: &str) -> String {
        fs::read_to_string(dx_testing::env_file(name)).expect("read test data")
    }

    #[test]
    fn root_biome_schema_matches_the_pinned_biome() {
        let pins: serde_json::Value =
            serde_json::from_str(&read_env_file("DX_PINS_JSON")).expect("pins json");
        let pinned = pins["tools"]["biome"]["version"]
            .as_str()
            .expect("pinned biome version");
        for config in ["DX_BIOME_JSON", "DX_BIOME_CFG_JSON"] {
            assert_eq!(schema_version(&read_env_file(config)), pinned, "{config}");
        }
    }

    #[test]
    fn format_parse_errors_are_findings() {
        let report = r#"{"summary":{},"diagnostics":[{"severity":"error","message":"Expected a property","category":"parse","location":{"path":"/s/a.json","start":{"line":5,"column":5},"end":{"line":5,"column":98}},"advices":[]},{"severity":"error","message":"Formatter would have printed the following content:","category":"format","location":{"path":"/s/b.json","start":{"line":0,"column":0},"end":{"line":0,"column":0}},"advices":[]}],"command":"format"}"#;
        let findings =
            parse_biome_format(report.as_bytes(), Some(1i32), &["/s/a.json", "/s/b.json"])
                .expect("parsed");
        let files: Vec<&str> = findings.iter().map(|found| found.file.as_str()).collect();
        assert_eq!(files, ["/s/a.json", "/s/b.json"]);
        assert_eq!(findings[0].finding.rule_id, "parse");
        assert_eq!(findings[1].finding.message, "file is not formatted");
        let stray = report.replace("/s/a.json", "/s/unknown.json");
        assert!(
            parse_biome_format(stray.as_bytes(), Some(1i32), &["/s/b.json"])
                .err()
                .is_some()
        );
    }
}
