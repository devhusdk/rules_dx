use dx_host::Os;

use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

use super::common::{FileFinding, ParseError, as_text, exit_agrees, finding, located_for};

const TOOL: &str = "swift_lint";

const FORMATTER_RULES: [&str; 8] = [
    "AddLines",
    "Indentation",
    "LineLength",
    "RemoveLine",
    "Spacing",
    "SpacingCharacter",
    "TrailingComma",
    "TrailingWhitespace",
];

#[inline]
pub fn parse_swift_lint(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_swift_lint_for(stdout, stderr, code, files, Os::host())
}

#[inline]
pub fn parse_swift_lint_for(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    if !as_text(TOOL, stdout)?.trim().is_empty() {
        return Err(shape("unexpected stdout".to_owned()));
    }
    let text = as_text(TOOL, stderr)?;
    let mut out = Vec::new();
    for line in text.lines() {
        out.extend(diagnostic(line, files, os)?);
    }
    let mut found = exit_agrees(TOOL, out, code, 1, "diagnostic")?;
    found.retain(|one| !FORMATTER_RULES.contains(&one.finding.rule_id.as_str()));
    Ok(found)
}

fn shape(detail: String) -> ParseError {
    ParseError::Shape { detail, tool: TOOL }
}

fn diagnostic(line: &str, files: &[&str], os: Os) -> Result<Option<FileFinding>, ParseError> {
    let bad = |detail: &str| shape(format!("{detail}: {line}"));
    let (file, rest) = located_for(TOOL, line, files, os)?;
    let mut parts = rest.splitn(3, ':');
    let (Some(row), Some(col), Some(tail)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(bad("line outside swift-format's grammar"));
    };
    let (Ok(row_no), Ok(col_no)) = (row.parse::<u64>(), col.parse::<u64>()) else {
        return Err(bad("position is not a number"));
    };
    let tail = tail.trim();
    if tail.starts_with("note:") {
        return Ok(None);
    }
    let body = tail
        .strip_prefix("error:")
        .ok_or_else(|| bad("unknown severity"))?
        .trim();
    let (rule, severity, message) = match body
        .strip_prefix('[')
        .and_then(|after| after.split_once("] "))
    {
        Some((rule, text)) if !rule.is_empty() => {
            (rule.to_owned(), ToolSeverity::Warning, text.to_owned())
        }
        _ => ("syntax".to_owned(), ToolSeverity::Error, body.to_owned()),
    };
    Ok(Some(finding(
        TOOL,
        file,
        rule,
        message,
        severity,
        TextPosition {
            line: row_no,
            column: col_no,
        },
        ColumnEncoding::Utf8,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["/s/a.swift", "/s/b.swift"];

    #[test]
    fn swift_lint_is_clean_on_exit_zero_without_lines() {
        let actual = parse_swift_lint(b"", b"", Some(0i32), &FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn swift_lint_names_style_findings_by_rule() {
        let err = b"/s/a.swift:2:13: error: [DoNotUseSemicolons] remove ';'\n";
        let found = parse_swift_lint(b"", err, Some(1i32), &FILES).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/s/a.swift");
        assert_eq!(found[0].finding.rule_id, "DoNotUseSemicolons");
        assert_eq!(found[0].finding.message, "remove ';'");
        assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(found[0].finding.start.line, 2);
        assert_eq!(found[0].finding.start.column, 13);
    }

    #[test]
    fn swift_lint_leaves_layout_to_the_formatter() {
        let err = b"/s/a.swift:2:1: error: [Indentation] unindent by 2 spaces\n\
            /s/a.swift:3:9: error: [Spacing] add 1 space\n\
            /s/a.swift:4:1: error: [EndOfLineComment] move end-of-line comment\n";
        let found = parse_swift_lint(b"", err, Some(1i32), &FILES).expect("parsed");
        let rules: Vec<&str> = found
            .iter()
            .map(|one| one.finding.rule_id.as_str())
            .collect();
        assert_eq!(rules, ["EndOfLineComment"]);
    }

    #[test]
    fn swift_lint_skips_the_note_below_a_finding() {
        let finding = "/s/a.swift:6:1: error: [NoAccessLevelOnExtensionDeclaration] remove this 'private' access modifier";
        let note = "/s/a.swift:7:5: note: add 'fileprivate' access modifier to this declaration";
        let err = format!("{finding}\n{note}\n");
        let found = parse_swift_lint(b"", err.as_bytes(), Some(1i32), &FILES).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.start.line, 6);
        assert!(
            parse_swift_lint(b"", note.as_bytes(), Some(1i32), &FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn swift_lint_reports_syntax_errors() {
        let err = b"/s/b.swift:1:6: error: expected identifier in function\n";
        let found = parse_swift_lint(b"", err, Some(1i32), &FILES).expect("parsed");
        assert_eq!(found[0].file, "/s/b.swift");
        assert_eq!(found[0].finding.rule_id, "syntax");
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn swift_lint_fails_closed_on_anything_it_does_not_know() {
        let ok = b"/s/a.swift:1:1: error: [Spacing] add 1 space\n";
        assert!(
            parse_swift_lint(b"", ok, Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_swift_lint(b"", b"", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_swift_lint(b"", b"", Some(2i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_swift_lint(b"", b"", None, &FILES).err().is_some());
        assert!(
            parse_swift_lint(b"junk", b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        let other = b"/s/c.swift:1:1: error: [Spacing] add 1 space\n";
        assert!(
            parse_swift_lint(b"", other, Some(1i32), &FILES)
                .err()
                .is_some()
        );
        let warn = b"/s/a.swift:1:1: warning: [Spacing] add 1 space\n";
        assert!(
            parse_swift_lint(b"", warn, Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_swift_lint(b"", &[0xff], Some(1i32), &FILES)
                .err()
                .is_some()
        );
    }

    #[test]
    fn swift_lint_names_an_unchecked_drive_path_in_full() {
        let line = b"C:/s/c.swift:1:1: error: [Spacing] add 1 space\n";
        let err =
            parse_swift_lint(b"", line, Some(1i32), &["C:/s/a.swift"]).expect_err("unchecked");
        assert!(
            matches!(err, ParseError::UnknownFile { ref path, .. } if path == "C:/s/c.swift"),
            "{err:?}"
        );
    }

    #[test]
    fn swift_lint_reads_forward_slashes_for_a_backslashed_file_only_on_windows() {
        let line = b"C:/s/a.swift:2:27: error: [DoNotUseSemicolons] remove ';'\n";
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            let parsed = parse_swift_lint_for(b"", line, Some(1), &["C:\\s\\a.swift"], os);
            if os == Os::Windows {
                let found = parsed.expect("parsed");
                assert_eq!(found[0].file, "C:\\s\\a.swift");
                assert_eq!(found[0].finding.start.column, 27);
            } else {
                assert!(
                    matches!(parsed, Err(ParseError::UnknownFile { .. })),
                    "{os:?}: {parsed:?}"
                );
            }
        }
    }
}
