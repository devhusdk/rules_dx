//! Parser for jvm diagnostics output.

use super::common::code_name;
use serde::Deserialize;

use super::common::{FileFinding, ParseError};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

fn warnings_as_errors(tool: &str) -> &'static str {
    match tool {
        "kotlinc" => "kotlinc.warnings.as.errors",
        "scalac" => "scalac.warnings.as.errors",
        _ => "compiler.err.warnings.and.werror",
    }
}

fn column_encoding(tool: &str) -> ColumnEncoding {
    match tool {
        "kotlinc" | "scalac" => ColumnEncoding::Utf16,
        _ => ColumnEncoding::ScalarsTabs { width: 8 },
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Log {
    diagnostics: Vec<Diagnostic>,
    exit: i32,
    tool: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Diagnostic {
    code: String,
    column: u64,
    file: String,
    line: u64,
    message: String,
    severity: String,
}

/// The check name in a leading `[Name]` of an Error Prone (javac) or wartremover (scalac, `[wartremover:Name]`) message.
fn check_name(tool: &str, code: &str, message: &str) -> Option<String> {
    let tagged = match tool {
        "javac" => code.ends_with(".error.prone"),
        "scalac" => message.starts_with("[wartremover:"),
        _ => false,
    };
    if !tagged {
        return None;
    }
    let name = message.strip_prefix('[')?.split_once(']')?.0;
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == ':' || c == '_');
    valid.then(|| name.to_owned())
}

/// Parses jvm diagnostics.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_jvm_diagnostics(
    tool: &'static str,
    bytes: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if code != Some(0i32) {
        return Err(ParseError::shape(
            tool,
            format!("driver exit {}", code_name(code)),
        ));
    }
    let log: Log = serde_json::from_slice(bytes).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool,
    })?;
    if log.tool != tool {
        return Err(ParseError::shape(tool, format!("log tool {:?}", log.tool)));
    }
    let promote = log
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code == warnings_as_errors(tool));
    let mut findings = Vec::new();
    let mut dropped: Option<String> = None;
    for diagnostic in log.diagnostics {
        if diagnostic.code == "scalac.missing.dep" {
            continue;
        }
        let severity = match diagnostic.severity.as_str() {
            "error" => ToolSeverity::Error,
            "warning" if promote => ToolSeverity::Error,
            "warning" => ToolSeverity::Warning,
            "note" => ToolSeverity::Info,
            other => {
                return Err(ParseError::shape(
                    tool,
                    format!("unknown severity {other:?}"),
                ));
            }
        };
        let owned = diagnostic.line > 0
            && diagnostic.column > 0
            && files.contains(&diagnostic.file.as_str());
        if !owned {
            let compiler_error = diagnostic.severity == "error"
                && diagnostic.code != warnings_as_errors(tool);
            if compiler_error && dropped.is_none() {
                dropped = Some(format!(
                    "{}: {} ({})",
                    diagnostic.file, diagnostic.message, diagnostic.code
                ));
            }
            continue;
        }
        let rule_id =
            check_name(tool, &diagnostic.code, &diagnostic.message).unwrap_or(diagnostic.code);
        findings.push(FileFinding {
            file: diagnostic.file,
            finding: Finding {
                tool_id: tool.to_owned(),
                rule_id,
                message: diagnostic.message,
                severity,
                start: TextPosition {
                    line: diagnostic.line,
                    column: diagnostic.column,
                },
                end: None,
                suggestions: Vec::new(),
                encoding: column_encoding(tool),
                related: Vec::new(),
            },
        });
    }
    let failed = findings
        .iter()
        .any(|found| matches!(found.finding.severity, ToolSeverity::Error));
    if log.exit != 0i32 && !failed && !(dropped.is_none() && promote) {
        let detail = dropped.map_or_else(
            || format!("{tool} exit {} with no error diagnostic", log.exit),
            |first| {
                format!(
                    "{tool} exit {} with no error in a checked file: {first}",
                    log.exit
                )
            },
        );
        return Err(ParseError::shape(tool, detail));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(exit: i32, diagnostics: &str) -> Vec<u8> {
        format!(r#"{{"tool":"javac","exit":{exit},"diagnostics":[{diagnostics}]}}"#).into_bytes()
    }

    fn entry(file: &str, line: u64, severity: &str, code: &str) -> String {
        format!(
            r#"{{"file":"{file}","line":{line},"column":{},"severity":"{severity}","code":"{code}","message":"m"}}"#,
            if line == 0 { 0i32 } else { 3i32 }
        )
    }

    #[test]
    fn missing_dependency_warning_is_not_a_file_finding() {
        let body = entry("s/A.scala", 4, "warning", "scalac.missing.dep");
        let scala_log = String::from_utf8(log(0, &body))
            .unwrap()
            .replace("\"javac\"", "\"scalac\"")
            .into_bytes();
        let found =
            parse_jvm_diagnostics("scalac", &scala_log, Some(0i32), &["s/A.scala"]).unwrap();
        assert!(found.is_empty(), "{found:?}");
    }

    fn named(tool: &str, file: &str, code: &str, message: &str) -> Vec<u8> {
        format!(
            r#"{{"tool":"{tool}","exit":0,"diagnostics":[{{"file":"{file}","line":4,"column":3,"severity":"warning","code":"{code}","message":"{message}"}}]}}"#
        )
        .into_bytes()
    }

    #[test]
    fn error_prone_check_name_is_the_rule_id() {
        let bytes = named(
            "javac",
            "j/A.java",
            "compiler.warn.error.prone",
            "[UnnamedVariable] Consider renaming",
        );
        let found = parse_jvm_diagnostics("javac", &bytes, Some(0i32), &["j/A.java"]).unwrap();
        assert_eq!(found[0].finding.rule_id, "UnnamedVariable");
    }

    #[test]
    fn untagged_or_foreign_messages_keep_their_code() {
        for (tool, code, message) in [
            ("javac", "compiler.warn.error.prone", "no tag"),
            ("javac", "compiler.warn.error.prone", "[bad name] x"),
            ("javac", "compiler.warn.raw.class.use", "[Tagged] x"),
            ("scalac", "scalac", "[Tagged] x"),
        ] {
            let bytes = named(tool, "j/A.java", code, message);
            let found = parse_jvm_diagnostics(tool, &bytes, Some(0i32), &["j/A.java"]).unwrap();
            assert_eq!(found[0].finding.rule_id, code);
        }
    }

    #[test]
    fn wartremover_wart_is_the_rule_id() {
        let bytes = named(
            "scalac",
            "s/A.scala",
            "scalac",
            "[wartremover:Null] null is disabled",
        );
        let found = parse_jvm_diagnostics("scalac", &bytes, Some(0i32), &["s/A.scala"]).unwrap();
        assert_eq!(found[0].finding.rule_id, "wartremover:Null");
    }

    #[test]
    fn maps_severity_code_and_position() {
        let body = [
            entry("j/A.java", 4, "error", "compiler.err.x"),
            entry("j/A.java", 5, "warning", "compiler.warn.y"),
            entry("j/A.java", 6, "note", "compiler.note.z"),
        ]
        .join(",");
        let found =
            parse_jvm_diagnostics("javac", &log(1, &body), Some(0i32), &["j/A.java"]).unwrap();
        let shape: Vec<_> = found
            .iter()
            .map(|f| {
                (
                    f.finding.start.line,
                    f.finding.rule_id.as_str(),
                    f.finding.severity,
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                (4u64, "compiler.err.x", ToolSeverity::Error),
                (5u64, "compiler.warn.y", ToolSeverity::Warning),
                (6u64, "compiler.note.z", ToolSeverity::Info),
            ]
        );
        assert_eq!(found[0].finding.start.column, 3);
        assert_eq!(found[0].finding.tool_id, "javac");
    }

    #[test]
    fn column_encoding_expands_tabs_like_javac() {
        let body = entry("j/A.java", 4, "error", "compiler.err.x");
        let found =
            parse_jvm_diagnostics("javac", &log(1, &body), Some(0i32), &["j/A.java"]).unwrap();
        assert_eq!(
            found[0].finding.encoding,
            ColumnEncoding::ScalarsTabs { width: 8 }
        );
    }

    #[test]
    fn werror_promotes_warnings_to_errors() {
        let body = [
            entry("j/A.java", 5, "warning", "compiler.warn.y"),
            entry("", 0, "error", "compiler.err.warnings.and.werror"),
        ]
        .join(",");
        let found =
            parse_jvm_diagnostics("javac", &log(1, &body), Some(0i32), &["j/A.java"]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn werror_over_warnings_in_unchecked_files_is_clean() {
        let body = [
            entry("gen/B.java", 5, "warning", "compiler.warn.y"),
            entry("", 0, "warning", "compiler.warn.options"),
            entry("", 0, "error", "compiler.err.warnings.and.werror"),
        ]
        .join(",");
        let found =
            parse_jvm_diagnostics("javac", &log(1, &body), Some(0i32), &["j/A.java"]).unwrap();
        assert!(found.is_empty(), "{found:?}");
        let failed = [body, entry("gen/B.java", 2, "error", "compiler.err.q")].join(",");
        assert!(
            parse_jvm_diagnostics("javac", &log(1, &failed), Some(0i32), &["j/A.java"]).is_err()
        );
    }

    #[test]
    fn clean_log_is_clean_and_other_files_are_dropped() {
        let actual = parse_jvm_diagnostics("javac", &log(0, ""), Some(0i32), &[]).unwrap();
        assert!(actual.is_empty(), "{actual:?}");
        let body = entry("gen/B.java", 2, "warning", "compiler.warn.y");
        let kept =
            parse_jvm_diagnostics("javac", &log(0, &body), Some(0i32), &["j/A.java"]).unwrap();
        assert!(kept.is_empty(), "{kept:?}");
    }

    #[test]
    fn failed_compile_with_nothing_kept_is_never_clean() {
        let body = entry("gen/B.java", 2, "error", "compiler.err.q");
        let err = parse_jvm_diagnostics("javac", &log(1, &body), Some(0i32), &["j/A.java"])
            .expect_err("dropped error")
            .to_string();
        assert!(
            err.contains("gen/B.java") && err.contains("compiler.err.q"),
            "{err}"
        );
        assert!(
            parse_jvm_diagnostics("javac", &log(1, ""), Some(0i32), &[])
                .err()
                .is_some()
        );
    }

    #[test]
    fn malformed_and_foreign_logs_fail() {
        assert!(
            parse_jvm_diagnostics("javac", b"not json", Some(0i32), &[])
                .err()
                .is_some()
        );
        assert!(
            parse_jvm_diagnostics("javac", b"", Some(0i32), &[])
                .err()
                .is_some()
        );
        assert!(
            parse_jvm_diagnostics("javac", &log(0, ""), Some(1i32), &[])
                .err()
                .is_some()
        );
        let other = br#"{"tool":"kotlinc","exit":0,"diagnostics":[]}"#;
        assert!(
            parse_jvm_diagnostics("javac", other, Some(0i32), &[])
                .err()
                .is_some()
        );
        let sev = entry("j/A.java", 1, "fatal", "c");
        assert!(
            parse_jvm_diagnostics("javac", &log(0, &sev), Some(0i32), &["j/A.java"])
                .err()
                .is_some()
        );
    }

    fn kotlin_log(exit: i32, diagnostics: &str) -> Vec<u8> {
        String::from_utf8(log(exit, diagnostics))
            .unwrap()
            .replace("\"javac\"", "\"kotlinc\"")
            .into_bytes()
    }

    #[test]
    fn kotlinc_columns_are_utf16_and_werror_uses_its_own_code() {
        let body = [
            entry("k/A.kt", 5, "warning", "UNUSED_VARIABLE"),
            entry("k/A.kt", 6, "error", "TYPE_MISMATCH"),
            entry("", 0, "error", "kotlinc.warnings.as.errors"),
        ]
        .join(",");
        let found =
            parse_jvm_diagnostics("kotlinc", &kotlin_log(1, &body), Some(0i32), &["k/A.kt"])
                .unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.tool_id, "kotlinc");
        assert_eq!(found[1].finding.rule_id, "TYPE_MISMATCH");
        assert_eq!(found[1].finding.encoding, ColumnEncoding::Utf16);
        assert!(
            parse_jvm_diagnostics("javac", &kotlin_log(0, ""), Some(0i32), &[])
                .err()
                .is_some()
        );
    }

    #[test]
    fn scalac_columns_are_utf16_and_werror_uses_its_own_code() {
        let body = [
            entry("s/A.scala", 5, "warning", "scalac"),
            entry("s/A.scala", 6, "error", "scalac"),
            entry("", 0, "error", "scalac.warnings.as.errors"),
        ]
        .join(",");
        let scala_log = String::from_utf8(log(1, &body))
            .unwrap()
            .replace("\"javac\"", "\"scalac\"")
            .into_bytes();
        let found =
            parse_jvm_diagnostics("scalac", &scala_log, Some(0i32), &["s/A.scala"]).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.tool_id, "scalac");
        assert_eq!(found[1].finding.rule_id, "scalac");
        assert_eq!(found[1].finding.encoding, ColumnEncoding::Utf16);
        assert!(
            parse_jvm_diagnostics("javac", &scala_log, Some(0i32), &[])
                .err()
                .is_some()
        );
    }
}
