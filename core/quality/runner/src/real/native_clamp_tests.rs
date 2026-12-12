use quality_finding::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

use super::{FileFinding, clamp_to_text};

fn clamped(text: &str, encoding: ColumnEncoding) -> (TextPosition, Option<u64>) {
    use std::fs;
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let path = dir.path().join("BUILD.bazel");
    fs::write(&path, text).expect("write");
    let mut found = FileFinding {
        file: path.to_string_lossy().into_owned(),
        finding: Finding {
            tool_id: "buildifier".to_owned(),
            rule_id: String::new(),
            message: "unexpected end of file".to_owned(),
            severity: ToolSeverity::Error,
            start: TextPosition {
                line: 99,
                column: 1,
            },
            end: None,
            suggestions: Vec::new(),
            encoding,
            related: Vec::new(),
        },
    };
    clamp_to_text(&mut found);
    let start = found.finding.start;
    let byte = quality_adapter::line_col_to_byte(text, start.line, start.column, encoding);
    (start, byte)
}

#[test]
fn clamp_lands_on_a_non_ascii_last_line_in_the_finding_units() {
    let text = "x = 1\ny = \"\u{1F600}\u{e9}\"";
    let (start, byte) = clamped(text, ColumnEncoding::Utf16);
    assert_eq!((start.line, start.column), (2, 10));
    assert_eq!(byte, Some(u64::try_from(text.len()).expect("len")));
    for encoding in [
        ColumnEncoding::Scalars,
        ColumnEncoding::Utf8,
        ColumnEncoding::ScalarsTabs { width: 4 },
    ] {
        let (_, other) = clamped(&format!("{text}\t\r"), encoding);
        assert_eq!(
            other,
            Some(u64::try_from(text.len()).expect("len") + 2),
            "{encoding:?}"
        );
    }
}
