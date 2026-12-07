//! Parser for bicep output.

use super::common::{FileFinding, ParseError, code_name, unformatted_at};
use super::sarif::parse_sarif;
use crate::{ColumnEncoding, ToolSeverity};
use serde_json::Value;

const TOOL: &str = "bicep";

const BICEP_SYNTAX_CODES: &[&str] = &[
    "BCP001", "BCP002", "BCP003", "BCP004", "BCP005", "BCP006", "BCP007", "BCP008", "BCP009",
    "BCP010", "BCP011", "BCP012", "BCP013", "BCP015", "BCP016", "BCP017", "BCP018", "BCP019",
    "BCP020", "BCP021", "BCP022", "BCP023", "BCP024", "BCP032", "BCP064", "BCP068", "BCP087",
    "BCP096", "BCP097", "BCP103", "BCP117", "BCP118", "BCP123", "BCP133", "BCP136", "BCP140",
    "BCP162", "BCP167", "BCP201", "BCP202", "BCP226", "BCP257", "BCP266", "BCP279", "BCP300",
    "BCP305", "BCP317", "BCP325", "BCP344", "BCP346", "BCP347", "BCP354", "BCP355", "BCP356",
    "BCP404", "BCP436",
];

/// Parses bicep lint.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_bicep_lint(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut log: Value =
        serde_json::from_slice(stdout).map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
    let runs = log.get_mut("runs").and_then(|value| value.as_array_mut());
    for run in runs.into_iter().flatten() {
        let results = run
            .get_mut("results")
            .and_then(|value| value.as_array_mut());
        for result in results.into_iter().flatten() {
            let locations = result
                .get_mut("locations")
                .and_then(|value| value.as_array_mut());
            for location in locations.into_iter().flatten() {
                let region_value = location
                    .get_mut("physicalLocation")
                    .and_then(|value| value.get_mut("region"))
                    .and_then(|value| value.as_object_mut());
                let Some(region) = region_value else {
                    continue;
                };
                if !region.contains_key("startColumn")
                    && let Some(offset) = region.remove("charOffset")
                {
                    drop(region.insert("startColumn".to_owned(), offset));
                }
            }
        }
    }
    let rewritten = serde_json::to_vec(&log).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    parse_sarif(TOOL, &rewritten, code, files, ColumnEncoding::Utf16)
}

/// Bicep syntax error.
#[must_use]
#[inline]
pub fn bicep_syntax_error<'input>(
    findings: &'input [FileFinding],
    file: &str,
) -> Option<&'input FileFinding> {
    findings.iter().find(|found| {
        found.file == file
            && found.finding.severity == ToolSeverity::Error
            && BICEP_SYNTAX_CODES.contains(&found.finding.rule_id.as_str())
    })
}

/// Parses bicep format.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_bicep_format(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    let stderr_text = String::from_utf8_lossy(stderr);
    if let Some(line) = stderr_text.lines().find(|line| line.contains("Error BCP")) {
        return Err(ParseError::shape(
            TOOL,
            format!("file does not parse: {line}"),
        ));
    }
    if code != Some(0i32) {
        return Err(ParseError::shape(
            TOOL,
            format!("unexpected exit {}", code_name(code)),
        ));
    }
    if stdout.is_empty() && !input.is_empty() {
        return Err(ParseError::shape(TOOL, "empty output for a non-empty file"));
    }
    if stdout == input {
        return Ok(Vec::new());
    }
    let formatted = stdout.split(|byte| *byte == b'\n');
    let original = input.split(|byte| *byte == b'\n');
    let line = formatted
        .clone()
        .zip(original.clone())
        .position(|(left, right)| left != right)
        .map_or_else(
            || formatted.count().min(original.count()),
            |index| index + 1,
        );
    Ok(vec![unformatted_at(
        TOOL,
        file,
        line as u64,
        1,
        ColumnEncoding::Utf16,
    )])
}

/// Bicep build compile error.
#[must_use]
#[inline]
pub fn bicep_build_compile_error(stderr: &[u8]) -> bool {
    String::from_utf8_lossy(stderr)
        .lines()
        .any(|line| line.contains(" : Error BCP"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "/scratch/a.bicep";

    fn sarif(results: &str) -> Vec<u8> {
        format!(
            "{{\"version\":\"2.1.0\",\"runs\":[{{\"tool\":{{\"driver\":{{\"name\":\"bicep\"}}}},\"results\":[{results}],\"columnKind\":\"utf16CodeUnits\"}}]}}"
        )
        .into_bytes()
    }

    fn result(rule: &str, level: &str, file: &str, line: u64, column: u64) -> String {
        let level_field = if level.is_empty() {
            String::new()
        } else {
            format!("\"level\":\"{level}\",")
        };
        format!(
            "{{\"ruleId\":\"{rule}\",{level_field}\"message\":{{\"text\":\"message {rule}\"}},\"locations\":[{{\"physicalLocation\":{{\"artifactLocation\":{{\"uri\":\"file://{file}\"}},\"region\":{{\"startLine\":{line},\"charOffset\":{column}}}}}}}]}}"
        )
    }

    #[test]
    fn format_syntax_error_on_stderr_is_an_error() {
        let src = b"param name string =\n";
        let err = b"/a.bicep(1,20) : Error BCP009: Expected a literal value.\n";
        assert!(
            parse_bicep_format(src, err, Some(0i32), src, FILE)
                .err()
                .is_some()
        );
    }

    #[test]
    fn format_syntax_error_with_exit_one_is_an_error() {
        let src = b"param name string =\n";
        let err = b"/a.bicep(1,20) : Error BCP009: Expected a literal value.\n";
        let message = parse_bicep_format(src, err, Some(1i32), src, FILE)
            .unwrap_err()
            .to_string();
        assert!(message.contains("BCP009"), "{message}");
    }

    #[test]
    fn syntax_error_is_found_only_for_an_error_level_parser_code_in_the_file() {
        let found = |rule: &str, level: &str, file: &str| {
            parse_bicep_lint(
                &sarif(&result(rule, level, file, 1, 20)),
                Some(1i32),
                &[FILE, "/scratch/b.bicep"],
            )
            .unwrap()
        };
        let syntax = found("BCP009", "error", FILE);
        assert_eq!(
            bicep_syntax_error(&syntax, FILE).unwrap().finding.rule_id,
            "BCP009"
        );
        let semantic = found("BCP033", "error", FILE);
        assert!(bicep_syntax_error(&semantic, FILE).is_none());
        let warning = found("BCP009", "", FILE);
        assert!(bicep_syntax_error(&warning, FILE).is_none());
        let other = found("BCP009", "error", "/scratch/b.bicep");
        assert!(bicep_syntax_error(&other, FILE).is_none());
    }

    #[test]
    fn build_compile_error_needs_an_error_level_bicep_code() {
        let error = b"/a.bicep(1,7) : Warning no-unused-params: Parameter \"unused\" is declared but never used.\n/a.bicep(2,21) : Error BCP033: Expected a value of type \"string\" but the provided value is of type \"1\".\n";
        assert!(bicep_build_compile_error(error));
        let warning = b"/a.bicep(1,7) : Warning no-unused-params: Parameter \"unused\" is declared but never used.\n";
        assert!(!bicep_build_compile_error(warning));
        assert!(!bicep_build_compile_error(
            b"Unhandled exception. System.IO.IOException\n"
        ));
    }

    #[test]
    fn clean_run_has_no_findings() {
        let actual = parse_bicep_lint(&sarif(""), Some(0i32), &[FILE]).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn warning_without_level_and_error_are_located() {
        let results = format!(
            "{},{}",
            result("no-unused-params", "", FILE, 1, 7),
            result("BCP033", "error", FILE, 2, 18)
        );
        let found = parse_bicep_lint(&sarif(&results), Some(1i32), &[FILE]).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(found[0].finding.rule_id, "no-unused-params");
        assert_eq!(
            (found[0].finding.start.line, found[0].finding.start.column),
            (1, 7)
        );
        assert_eq!(found[1].finding.severity, ToolSeverity::Error);
        assert_eq!(found[1].finding.encoding, ColumnEncoding::Utf16);
        assert_eq!(found[1].file, FILE);
    }

    #[test]
    fn column_after_multibyte_text_counts_utf16_units() {
        let results = result("BCP001", "error", FILE, 1, 9);
        let found = parse_bicep_lint(&sarif(&results), Some(1i32), &[FILE]).unwrap();
        assert_eq!(found[0].finding.start.column, 9);
        assert_eq!(found[0].finding.encoding, ColumnEncoding::Utf16);
    }

    #[test]
    fn nonzero_exit_with_no_results_is_an_error() {
        assert!(
            parse_bicep_lint(&sarif(""), Some(1i32), &[FILE])
                .err()
                .is_some()
        );
        assert!(parse_bicep_lint(&sarif(""), None, &[FILE]).err().is_some());
    }

    #[test]
    fn malformed_output_is_an_error() {
        assert!(parse_bicep_lint(b"", Some(0i32), &[FILE]).err().is_some());
        assert!(
            parse_bicep_lint(b"Unhandled exception", Some(1i32), &[FILE])
                .err()
                .is_some()
        );
        assert!(
            parse_bicep_lint(b"{\"runs\":", Some(0i32), &[FILE])
                .err()
                .is_some()
        );
    }

    #[test]
    fn result_in_an_unknown_file_is_an_error() {
        let results = result("BCP033", "error", "/elsewhere/b.bicep", 1, 1);
        assert!(
            parse_bicep_lint(&sarif(&results), Some(1i32), &[FILE])
                .err()
                .is_some()
        );
    }

    #[test]
    fn result_in_a_known_dependency_is_kept_for_the_caller_to_filter() {
        let dependency = "/scratch/lib.bicep";
        let results = result("BCP033", "error", dependency, 1, 1);
        let found = parse_bicep_lint(&sarif(&results), Some(1i32), &[FILE, dependency]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, dependency);
    }

    #[test]
    fn format_clean_and_unformatted() {
        let source = b"param x string\n";
        let actual = parse_bicep_format(source, b"", Some(0i32), source, FILE).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
        let found =
            parse_bicep_format(source, b"", Some(0i32), b"param   x string\n", FILE).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.start.line, 1);
        let reflowed = parse_bicep_format(b"a\nb\n", b"", Some(0i32), b"a\nb  \n", FILE).unwrap();
        assert_eq!(reflowed[0].finding.start.line, 2);
    }

    #[test]
    fn format_failures_are_errors() {
        assert!(
            parse_bicep_format(b"", b"", Some(0i32), b"param x string\n", FILE)
                .err()
                .is_some()
        );
        assert!(
            parse_bicep_format(b"param x string\n", b"", Some(1i32), b"", FILE)
                .err()
                .is_some()
        );
        assert!(
            parse_bicep_format(b"param x string\n", b"", None, b"", FILE)
                .err()
                .is_some()
        );
        let actual = parse_bicep_format(b"", b"", Some(0i32), b"", FILE).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
    }
}
