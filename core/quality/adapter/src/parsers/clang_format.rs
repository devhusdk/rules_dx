use super::common::{
    FileFinding, ParseError, known, missing, path_row_col, require_findings, unformatted_at,
};
use crate::ColumnEncoding;

const TOOL: &str = "clang_format";
const VIOLATION_TAIL: &str = "error: code should be clang-formatted [-Wclang-format-violations]";

fn violation_at(line: &str) -> Option<(&str, u64, u64)> {
    let head = line.strip_suffix(VIOLATION_TAIL)?;
    let (path, row, column) = path_row_col(head.trim_end().strip_suffix(':')?)?;
    if row < 1 || column < 1 {
        return None;
    }
    Some((path, row, column))
}

fn is_caret(line: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty() && trimmed.bytes().all(|byte| byte == b'^')
}

#[inline]
pub fn parse_clang_format(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = String::from_utf8_lossy(stderr);
    let mut ordered: Vec<(&str, u64, u64)> = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        let Some((path, row, column)) = violation_at(line) else {
            return Err(missing(TOOL, "violation", line));
        };
        if !ordered.iter().any(|pair| pair.0 == path) {
            ordered.push((path, row, column));
        }
        let Some(source) = lines.next() else {
            return Err(ParseError::shape(TOOL, "truncated violation"));
        };
        if lines.next_if(|next| is_caret(next)).is_none() && source.is_ascii() {
            return Err(ParseError::shape(TOOL, "truncated violation"));
        }
    }
    let mut findings = Vec::new();
    for (path, row, column) in ordered {
        findings.push(unformatted_at(
            TOOL,
            known(TOOL, files, path)?,
            row,
            column,
            ColumnEncoding::Utf8,
        ));
    }
    require_findings(TOOL, &findings, code)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = "cc/tests/fixtures/clang_format/Sample.c:1:11: error: code should be clang-formatted [-Wclang-format-violations]\nint greet( const char*name){return 0;}\n          ^\n";

    #[test]
    fn clang_format_accepts_non_ascii_source_lines_without_a_caret() {
        let violation = "error: code should be clang-formatted [-Wclang-format-violations]";
        let output = format!(
            "a.cpp:2:11: {violation}\nauto x  = \"µs\";\na.cpp:2:12: {violation}\nauto x  = \"µs\";\nb.cpp:1:4: {violation}\nint  b;\n   ^\n"
        );
        let findings =
            parse_clang_format(output.as_bytes(), Some(1i32), &["a.cpp", "b.cpp"]).expect("parsed");
        let at: Vec<_> = findings
            .iter()
            .map(|found| (found.file.as_str(), found.finding.start.column))
            .collect();
        assert_eq!(at, [("a.cpp", 11), ("b.cpp", 4)]);
        let latin1 = format!("a.cpp:1:4: {violation}\nint  a; // ");
        let mut bytes = latin1.into_bytes();
        bytes.extend([0xb5, b'\n']);
        let found = parse_clang_format(&bytes, Some(1i32), &["a.cpp"]).expect("latin-1 parsed");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn clang_format_reports_violation_files() {
        let findings = parse_clang_format(
            DIRTY.as_bytes(),
            Some(1i32),
            &["cc/tests/fixtures/clang_format/Sample.c"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "cc/tests/fixtures/clang_format/Sample.c");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        assert_eq!(findings[0].finding.start.line, 1);
        assert_eq!(findings[0].finding.start.column, 11);
        let clean = parse_clang_format(
            b"",
            Some(0i32),
            &["cc/tests/fixtures/clang_format/Sample.c"],
        )
        .expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_clang_format(
                b"",
                Some(1i32),
                &["cc/tests/fixtures/clang_format/Sample.c"]
            )
            .err()
            .is_some()
        );
        assert!(
            parse_clang_format(DIRTY.as_bytes(), Some(1i32), &["other.c"])
                .err()
                .is_some()
        );
        assert!(
            parse_clang_format(&[0xff], Some(1i32), &["x"])
                .err()
                .is_some()
        );
        assert!(parse_clang_format(
            b"cc/tests/fixtures/clang_format/Sample.c:1:11: error: code should be clang-formatted [-Wclang-format-violations]\n",
            Some(1i32),
            &["cc/tests/fixtures/clang_format/Sample.c"],
        )
        .err().is_some());
    }
}
