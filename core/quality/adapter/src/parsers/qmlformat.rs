//! Parser for qmlformat output.

use super::common::{FileFinding, ParseError, rewrite_format};
use crate::ColumnEncoding;

/// Parses qmlformat.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_qmlformat(
    stdout: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    rewrite_format(
        "qmlformat",
        stdout,
        code,
        input,
        file,
        ColumnEncoding::Scalars,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORMATTED: &[u8] = b"import QtQuick\n\nItem {\n}\n";

    #[test]
    fn qmlformat_reports_a_file_whose_formatted_output_differs() {
        let findings = parse_qmlformat(
            FORMATTED,
            Some(0_i32),
            b"import QtQuick\nItem {}\n",
            "a.qml",
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "a.qml");
        let clean = parse_qmlformat(FORMATTED, Some(0_i32), FORMATTED, "a.qml").expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_qmlformat(FORMATTED, Some(1_i32), FORMATTED, "a.qml")
                .err()
                .is_some()
        );
        assert!(
            parse_qmlformat(FORMATTED, None, FORMATTED, "a.qml")
                .err()
                .is_some()
        );
        assert!(
            parse_qmlformat(&[0xff], Some(0_i32), b"", "a.qml")
                .err()
                .is_some()
        );
    }
}
