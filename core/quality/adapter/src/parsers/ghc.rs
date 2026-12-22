use dx_path_core::host::Os;
use serde_json::Value;

use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

use super::common::{FileFinding, ParseError, as_text, finding, require_error};

const TOOL: &str = "ghc";

const INCONSISTENT_FLAGS: u64 = 74335;

#[inline]
pub fn parse_ghc(
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_ghc_for(output, code, files, Os::host())
}

fn parse_ghc_for(
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, output)?;
    let mut found = Vec::new();
    for raw in text.lines() {
        let Ok(Value::Object(object)) = serde_json::from_str::<Value>(raw.trim()) else {
            continue;
        };
        if !object.contains_key("version") || !object.contains_key("span") {
            continue;
        }
        let severity = match object.get("severity").and_then(Value::as_str) {
            Some("Error") => ToolSeverity::Error,
            Some("Warning") => ToolSeverity::Warning,
            _ => continue,
        };
        let joined = object
            .get("message")
            .and_then(Value::as_array)
            .map(|lines| {
                lines
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        let message = joined.split_whitespace().collect::<Vec<_>>().join(" ");
        if message.is_empty() {
            return Err(ParseError::shape(TOOL, format!("malformed message: {raw}")));
        }
        let rule_id = object
            .get("code")
            .filter(|candidate| candidate.is_number())
            .map_or_else(String::new, |number| format!("GHC-{number}"));
        let located = object.get("span").and_then(|span| {
            let file = span.get("file")?.as_str()?;
            let start = span.get("start")?;
            Some((
                file,
                start.get("line")?.as_u64()?,
                start.get("column")?.as_u64()?,
            ))
        });
        let Some((path, line, column)) = located else {
            if object.get("code").and_then(Value::as_u64) == Some(INCONSISTENT_FLAGS) {
                continue;
            }
            let Some(file) = files.first().filter(|_| severity == ToolSeverity::Warning) else {
                return Err(ParseError::shape(
                    TOOL,
                    format!("error without a source span: {message}"),
                ));
            };
            found.push(finding(
                TOOL,
                file,
                rule_id,
                message,
                severity,
                TextPosition { column: 1, line: 1 },
                ColumnEncoding::ScalarsTabs { width: 8 },
            ));
            continue;
        };
        let native = native_slashes(path, os);
        let name = native.strip_prefix("./").unwrap_or(&native);
        let Some(file) = files
            .iter()
            .copied()
            .find(|file| native_slashes(file, os) == name)
        else {
            if severity == ToolSeverity::Error {
                return Err(ParseError::UnknownFile {
                    path: name.to_owned(),
                    tool: TOOL,
                });
            }
            continue;
        };
        found.push(finding(
            TOOL,
            file,
            rule_id,
            message,
            severity,
            TextPosition { column, line },
            ColumnEncoding::ScalarsTabs { width: 8 },
        ));
    }
    require_error(TOOL, &found, code, text)?;
    Ok(found)
}

fn native_slashes(path: &str, os: Os) -> alloc::borrow::Cow<'_, str> {
    if os == Os::Windows && path.contains('\\') {
        alloc::borrow::Cow::Owned(path.replace('\\', "/"))
    } else {
        alloc::borrow::Cow::Borrowed(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "hs/A.hs";

    fn line(file: &str, severity: &str, code: &str, message: &str) -> String {
        format!(
            "{{\"version\":\"1.1\",\"ghcVersion\":\"ghc-9.10.3\",\"span\":{{\"file\":\"{file}\",\"start\":{{\"line\":3,\"column\":7}},\"end\":{{\"line\":3,\"column\":9}}}},\"severity\":\"{severity}\",\"code\":{code},\"rendered\":\"x\",\"message\":[\"{message}\"],\"hints\":[]}}\n"
        )
    }

    fn spanless(severity: &str, code: &str, message: &str) -> String {
        format!(
            "{{\"version\":\"1.1\",\"ghcVersion\":\"ghc-9.12.5\",\"span\":null,\"severity\":\"{severity}\",\"code\":{code},\"rendered\":\"x\",\"message\":[\"{message}\"],\"hints\":[]}}\n"
        )
    }

    #[test]
    fn ghc_reports_a_type_error_with_its_code_and_position() {
        let text = line(FILE, "Error", "83865", "Couldn't match type");
        let found = parse_ghc(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, FILE);
        assert_eq!(found[0].finding.rule_id, "GHC-83865");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.start.line, 3);
        assert_eq!(found[0].finding.start.column, 7);
    }

    #[test]
    fn ghc_counts_a_tab_as_eight_columns() {
        let text = line(FILE, "Error", "83865", "Couldn't match type");
        let found = parse_ghc(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
        let encoding = found[0].finding.encoding;
        assert_eq!(encoding, ColumnEncoding::ScalarsTabs { width: 8 });
        assert_eq!(
            crate::line_col_to_byte("\tx = undefinedVar", 1, 9, encoding),
            Some(1)
        );
    }

    #[test]
    fn ghc_reports_warnings_and_a_null_code_has_no_rule() {
        let text = format!(
            "{}{}",
            line(FILE, "Warning", "40910", "Defined but not used"),
            line(FILE, "Warning", "null", "Odd")
        );
        let found = parse_ghc(text.as_bytes(), Some(0i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].finding.rule_id, "GHC-40910");
        assert_eq!(found[1].finding.rule_id, "");
        assert_eq!(found[1].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn ghc_werror_warning_with_a_nonzero_exit_and_no_error_fails() {
        let text = line(FILE, "Warning", "40910", "Defined but not used");
        let err = parse_ghc(text.as_bytes(), Some(1i32), &[FILE]).expect_err("failed");
        assert!(err.to_string().contains("Defined but not used"), "{err}");
    }

    #[test]
    fn ghc_drops_a_warning_outside_the_checked_files() {
        let text = format!(
            "{}{}",
            line("hs/Dep.hs", "Warning", "40910", "w"),
            line(FILE, "Error", "1", "e")
        );
        let found = parse_ghc(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn ghc_error_outside_the_checked_files_fails_and_names_it() {
        let text = line("hs/Dep.hs", "Error", "1", "e");
        let err = parse_ghc(text.as_bytes(), Some(1i32), &[FILE]).expect_err("failed");
        assert!(err.to_string().contains("hs/Dep.hs"));
    }

    #[test]
    fn ghc_error_with_a_null_span_fails_with_its_message() {
        let text = spanless("Error", "82272", "module `B' cannot be found locally");
        let err = parse_ghc(text.as_bytes(), Some(1i32), &[FILE]).expect_err("failed");
        assert!(err.to_string().contains("module `B' cannot"), "{err}");
    }

    #[test]
    fn ghc_warning_with_a_null_span_is_on_the_first_file() {
        let unused = "The following packages were specified via -package or -package-id flags, but were not needed for compilation: - text-2.1.2";
        let hpc =
            "Hpc can't be used with `-fno-code' backend compiling to nothing. Ignoring -fhpc.";
        for (code, message, wanted) in [("42258", unused, 1), ("74335", hpc, 0)] {
            let text = spanless("Warning", code, message);
            let found = parse_ghc(text.as_bytes(), Some(0i32), &[FILE, "hs/B.hs"]).expect("parsed");
            assert_eq!(found.len(), wanted, "{message}");
            for entry in found {
                assert_eq!(entry.file, FILE);
                assert_eq!(entry.finding.message, message);
                assert_eq!(entry.finding.start, TextPosition { column: 1, line: 1 });
            }
        }
    }

    #[test]
    fn ghc_nonzero_exit_without_json_fails() {
        let err = parse_ghc(b"ghc: panic\n", Some(1i32), &[FILE]).expect_err("failed");
        assert!(err.to_string().contains("ghc: panic"), "{err}");
    }

    #[test]
    fn ghc_skips_non_json_lines_on_a_clean_run() {
        let found = parse_ghc(b"[1 of 1] Compiling A\n", Some(0i32), &[FILE]).expect("parsed");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn ghc_backslash_separates_only_on_windows() {
        let text = line("hs\\\\A.hs", "Error", "1", "e");
        let windows =
            parse_ghc_for(text.as_bytes(), Some(1i32), &[FILE], Os::Windows).expect("parsed");
        assert_eq!(windows.len(), 1, "{windows:?}");
        let linux = parse_ghc_for(text.as_bytes(), Some(1i32), &[FILE], Os::Linux)
            .expect_err("a backslash path is unknown on linux");
        assert!(matches!(linux, ParseError::UnknownFile { .. }), "{linux:?}");
    }
}
