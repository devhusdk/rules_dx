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

impl BiomeLocation {
    const fn is_whole_file(&self) -> bool {
        self.start.line == 0 && self.start.column == 0 && self.end.line == 0 && self.end.column == 0
    }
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

fn position(at: &BiomePosition) -> TextPosition {
    TextPosition {
        line: at.line.max(1),
        column: at.column.max(1),
    }
}

fn reported(file: &str, diagnostic: &BiomeDiagnostic) -> Result<FileFinding, ParseError> {
    let location = &diagnostic.location;
    Ok(FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: "biome".to_owned(),
            rule_id: diagnostic.category.clone(),
            message: diagnostic.message.clone(),
            severity: biome_severity(&diagnostic.severity)?,
            start: position(&location.start),
            end: (!location.is_whole_file()).then(|| position(&location.end)),
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    })
}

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
        if diagnostic.category.starts_with("internalError/") {
            return Err(ParseError::Incomplete {
                detail: format!("{checked}: {}", diagnostic.message),
                tool: TOOL,
            });
        }
        findings.push(reported(checked, diagnostic)?);
    }
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} with an empty diagnostics array", code_name(code)),
            tool: TOOL,
        });
    }
    Ok(findings)
}

#[inline]
pub fn parse_biome_format(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    const TOOL: &str = "biome_format";
    const REGISTRY: &str = "biome";
    const UNFORMATTED: &str = "Formatter would have printed the following content:";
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
        let checked = known_native(TOOL, files, &diagnostic.location.path)?;
        if diagnostic.category == "parse" {
            findings.push(reported(checked, diagnostic)?);
            continue;
        }
        if diagnostic.category != "format" {
            return Err(ParseError::Shape {
                detail: format!("unexpected category {:?}", diagnostic.category),
                tool: TOOL,
            });
        }
        if !diagnostic.location.is_whole_file() {
            return Err(ParseError::Shape {
                detail: "format diagnostic outside 0:0".to_owned(),
                tool: TOOL,
            });
        }
        if diagnostic.message != UNFORMATTED {
            findings.push(reported(checked, diagnostic)?);
            continue;
        }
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

    const TOO_LARGE: &str = "The size of the file is 1.2 MiB, which exceeds the configured maximum of 1.0 MiB for this project.\nUse the `files.maxSize` configuration to change the maximum size of files processed, or `files.includes` to ignore the file.";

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

    fn whole_file(command: &str, category: &str, message: &str) -> String {
        serde_json::json!({
            "command": command,
            "diagnostics": [{
                "advices": [],
                "category": category,
                "location": {
                    "end": {"column": 0, "line": 0},
                    "path": "/s/big.js",
                    "start": {"column": 0, "line": 0},
                },
                "message": message,
                "severity": "warning",
            }],
        })
        .to_string()
    }

    #[test]
    fn a_file_over_the_size_limit_is_reported_with_the_reason() {
        let files = ["/s/big.js"];
        let lint = whole_file("lint", "lint", TOO_LARGE);
        let format = whole_file("format", "format", TOO_LARGE);
        for found in [
            parse_biome_lint(lint.as_bytes(), Some(0i32), &files).expect("lint"),
            parse_biome_format(format.as_bytes(), Some(0i32), &files).expect("format"),
        ] {
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].finding.message, TOO_LARGE);
            assert_eq!(found[0].finding.start, TextPosition { column: 1, line: 1 });
            assert_eq!(found[0].finding.end, None);
        }
    }

    #[test]
    fn a_file_biome_cannot_read_is_an_infrastructure_failure() {
        let message = "Biome couldn't read the following file, maybe for permissions reasons or it doesn't exist: /s/big.js";
        let report = whole_file("lint", "internalError/fs", message);
        let err = parse_biome_lint(report.as_bytes(), Some(1i32), &["/s/big.js"])
            .expect_err("unread file");
        assert!(err.to_string().contains(message), "{err}");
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
