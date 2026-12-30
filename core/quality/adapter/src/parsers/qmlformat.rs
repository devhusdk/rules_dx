use super::common::{FileFinding, ParseError, rewrite_format};

#[inline]
pub fn parse_qmlformat(
    stdout: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    rewrite_format("qmlformat", &unix_newlines(stdout), code, input, file)
}

fn unix_newlines(text: &[u8]) -> Vec<u8> {
    text.split_inclusive(|byte| *byte == b'\n')
        .flat_map(|line| match line.strip_suffix(b"\r\n") {
            Some(kept) => [kept, b"\n"],
            None => [line, b""],
        })
        .flatten()
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORMATTED: &[u8] = b"import QtQuick\n\nItem {\n}\n";

    #[test]
    fn qmlformat_ignores_the_line_ends_a_text_mode_stdout_adds() {
        let text_mode = b"import QtQuick\r\n\r\nItem {\r\n}\r\n";
        let clean = parse_qmlformat(text_mode, Some(0i32), FORMATTED, "a.qml").expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        let dirty = parse_qmlformat(text_mode, Some(0i32), text_mode, "a.qml").expect("parsed");
        assert_eq!(dirty.len(), 1);
    }

    #[test]
    fn qmlformat_reports_a_file_whose_formatted_output_differs() {
        let findings =
            parse_qmlformat(FORMATTED, Some(0i32), b"import QtQuick\nItem {}\n", "a.qml")
                .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "a.qml");
        let clean = parse_qmlformat(FORMATTED, Some(0i32), FORMATTED, "a.qml").expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        assert!(
            parse_qmlformat(FORMATTED, Some(1i32), FORMATTED, "a.qml")
                .err()
                .is_some()
        );
        assert!(
            parse_qmlformat(FORMATTED, None, FORMATTED, "a.qml")
                .err()
                .is_some()
        );
        assert!(
            parse_qmlformat(&[0xff], Some(0i32), b"", "a.qml")
                .err()
                .is_some()
        );
    }
}
