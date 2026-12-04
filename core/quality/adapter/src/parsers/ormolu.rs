//! Parser for ormolu output.

use super::common::{
    FileFinding, ParseError, as_text, code_name, finding, known_native, unformatted_at,
};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const TOOL: &str = "ormolu";

/// Parses ormolu.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_ormolu(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let out = as_text(TOOL, stdout)?;
    let err = as_text(TOOL, stderr)?;
    if !out.trim().is_empty() {
        return Err(ParseError::shape(TOOL, "unexpected stdout"));
    }
    match code {
        Some(0) if err.trim().is_empty() => Ok(Vec::new()),
        Some(100) => unformatted_files(err, files),
        Some(0) => Err(ParseError::shape(TOOL, "exit 0 with output")),
        _ => failure(err, files, code),
    }
}

fn unformatted_files(stderr: &str, files: &[&str]) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings: Vec<FileFinding> = Vec::new();
    for line in stderr.lines() {
        if line.is_empty() || line.starts_with(['@', ' ', '+', '-']) {
            continue;
        }
        let file = known_native(TOOL, files, line.trim_end())?;
        if !findings.iter().any(|f| f.file == file) {
            findings.push(unformatted_at(TOOL, file, 1, 1, ColumnEncoding::Scalars));
        }
    }
    if findings.is_empty() {
        return Err(ParseError::shape(TOOL, "exit 100 without a file header"));
    }
    Ok(findings)
}

fn failure(
    stderr: &str,
    files: &[&str],
    code: Option<i32>,
) -> Result<Vec<FileFinding>, ParseError> {
    let lines: Vec<&str> = stderr.lines().collect();
    let mut findings = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if line.starts_with(' ') || line.trim().is_empty() {
            continue;
        }
        let Some((file, row, column)) = locate(line, files) else {
            continue;
        };
        let message = lines
            .iter()
            .skip(index + 1)
            .take_while(|next| next.starts_with(' '))
            .map(|next| next.trim())
            .collect::<Vec<_>>()
            .join(" ");
        findings.push(finding(
            TOOL,
            file,
            String::new(),
            if message.is_empty() {
                "ormolu failed".to_owned()
            } else {
                message
            },
            ToolSeverity::Error,
            TextPosition { line: row, column },
            ColumnEncoding::ScalarsTabs { width: 8 },
        ));
    }
    if findings.is_empty() {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {} without a located error", code_name(code)),
        ));
    }
    Ok(findings)
}

fn locate<'input>(line: &str, files: &[&'input str]) -> Option<(&'input str, u64, u64)> {
    let file = files.iter().find(|file| {
        line.strip_prefix(**file)
            .is_some_and(|rest| rest.starts_with(':'))
    })?;
    let rest = line.strip_prefix(*file)?.strip_prefix(':')?;
    let (row, column) = if let Some(span) = rest.strip_prefix('(') {
        let (row, after) = span.split_once(',')?;
        (row, after.split(')').next()?)
    } else {
        let mut parts = rest.split(':');
        let row = parts.next()?;
        (row, parts.next()?.split(['-', ' ']).next()?)
    };
    let row: u64 = row.parse().ok()?;
    let column: u64 = column.parse().ok()?;
    Some((file, row.max(1), column.max(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 2] = ["/s/a.hs", "/s/b.hs"];
    const DIRTY: &str = "/s/a.hs\n@@ -1,4 +1,5 @@\n  module B where\n- main::IO()\n- main   =   putStrLn    \"héllo\"\n\n+ main :: IO ()\n+ main = putStrLn \"héllo\"\n+\n";
    const BROKEN: &str = "/s/b.hs:2:8\n  The GHC parser (in Haddock mode) failed:\n  [GHC-58481] parse error on input `='\n";

    #[test]
    fn ormolu_clean_is_empty() {
        let actual = parse_ormolu(b"", b"", Some(0_i32), &FILES).expect("ok");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn ormolu_reports_an_unformatted_file_with_a_non_ascii_diff() {
        let findings = parse_ormolu(b"", DIRTY.as_bytes(), Some(100_i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/a.hs");
        assert_eq!(findings[0].finding.message, "file is not formatted");
    }

    #[test]
    fn ormolu_locates_a_parse_error() {
        let findings = parse_ormolu(b"", BROKEN.as_bytes(), Some(3_i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/b.hs");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(findings[0].finding.start.line, 2);
        assert_eq!(findings[0].finding.start.column, 8);
        assert!(findings[0].finding.message.contains("parse error"));
    }

    #[test]
    fn ormolu_counts_a_tab_as_eight_columns() {
        let findings = parse_ormolu(b"", BROKEN.as_bytes(), Some(3_i32), &FILES).expect("ok");
        let encoding = findings[0].finding.encoding;
        assert_eq!(encoding, ColumnEncoding::ScalarsTabs { width: 8 });
        assert_eq!(
            crate::line_col_to_byte("\tx = undefinedVar", 1, 9, encoding),
            Some(1)
        );
    }

    #[test]
    fn ormolu_locates_a_multi_line_span_at_its_start() {
        let spanned =
            "/s/b.hs:(2,8)-(3,4): error:\n  The GHC parser failed:\n  parse error on input `='\n";
        let findings = parse_ormolu(b"", spanned.as_bytes(), Some(3_i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/b.hs");
        assert_eq!(findings[0].finding.start.line, 2);
        assert_eq!(findings[0].finding.start.column, 8);
        assert!(findings[0].finding.message.contains("parse error"));
    }

    #[test]
    fn ormolu_rejects_a_malformed_span() {
        for broken in [
            "/s/b.hs:(2)-(3,4): error:\n  x\n",
            "/s/b.hs:(2,x): error:\n  x\n",
        ] {
            assert!(
                parse_ormolu(b"", broken.as_bytes(), Some(3_i32), &FILES)
                    .err()
                    .is_some(),
                "{broken}"
            );
        }
    }

    #[test]
    fn ormolu_never_reports_a_failure_as_clean() {
        assert!(
            parse_ormolu(b"", b"", Some(100_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_ormolu(b"", b"", Some(3_i32), &FILES).err().is_some());
        assert!(
            parse_ormolu(b"", b"", Some(102_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_ormolu(b"", b"", None, &FILES).err().is_some());
        assert!(
            parse_ormolu(b"", b"boom\n", Some(1_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_ormolu(b"", b"warning\n", Some(0_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_ormolu(b"x\n", b"", Some(0_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_ormolu(b"", b"/s/other.hs\n@@\n", Some(100_i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_ormolu(b"", &[0xff], Some(100_i32), &FILES)
                .err()
                .is_some()
        );
    }
}
