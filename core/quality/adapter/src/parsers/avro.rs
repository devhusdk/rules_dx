use super::common::{FileFinding, ParseError, code_name, excerpt, finding, missing};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "avro_tools";
const EXCEPTION: &str = "Exception in thread \"main\" ";
const NO_SCHEMA: &str = "the IDL file does not contain a schema nor a protocol.";
const WARNING: &str = "Warning: Line ";

fn number(text: &str) -> Option<u64> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn strip_class(mut text: &str) -> &str {
    while let Some((head, rest)) = text.split_once(": ") {
        let class = !head.is_empty()
            && head.contains('.')
            && head
                .chars()
                .all(|ch| ch.is_alphanumeric() || ch == '.' || ch == '$');
        if !class {
            break;
        }
        text = rest;
    }
    text
}

type Place = (TextPosition, ColumnEncoding);

fn jackson_position(line: &str) -> Option<Place> {
    let rest = line.split_once("line: ")?.1;
    let row = number(rest)?;
    let column = rest
        .split_once("column: ")
        .and_then(|(_, tail)| number(tail));
    Some((
        TextPosition {
            line: row,
            column: column.unwrap_or(0),
        },
        ColumnEncoding::Utf8,
    ))
}

fn idl_position(message: &str) -> Option<Place> {
    let rest = message.strip_prefix("line ")?;
    let row = number(rest)?;
    let tail = rest.split_once(':')?.1;
    let zero_based = number(tail)?;
    Some((
        TextPosition {
            line: row,
            column: zero_based + 1,
        },
        ColumnEncoding::Scalars,
    ))
}

fn warning(text: &str, hint: &str, file: &str) -> Option<FileFinding> {
    let (row, rest) = text.split_once(", char ")?;
    let (column, message) = rest.split_once(": ")?;
    Some(finding(
        TOOL,
        file,
        "warning".to_owned(),
        format!("{message} {hint}").trim().to_owned(),
        ToolSeverity::Warning,
        TextPosition {
            line: row.parse().ok()?,
            column: column.parse().ok()?,
        },
        ColumnEncoding::Scalars,
    ))
}

#[inline]
pub fn parse_avro(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if !matches!(code, Some(0i32 | 1i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!("unexpected exit {}", code_name(code)),
        ));
    }
    let err =
        core::str::from_utf8(stderr).map_err(|err| ParseError::shape(TOOL, err.to_string()))?;
    let first = files
        .first()
        .ok_or_else(|| ParseError::shape(TOOL, "no checked file".to_owned()))?;
    let mut lines = err.lines();
    let mut findings = Vec::new();
    let mut found: Option<(String, Place)> = None;
    while let Some(line) = lines.next() {
        if let Some(text) = line.strip_prefix(WARNING) {
            let hint = lines.next().unwrap_or_default();
            findings.push(
                warning(text, hint, first)
                    .ok_or_else(|| missing(TOOL, "warning position", line))?,
            );
            continue;
        }
        let Some(text) = line.strip_prefix(EXCEPTION).or_else(|| {
            line.strip_prefix("Error: ")
                .filter(|&text| text == NO_SCHEMA)
        }) else {
            continue;
        };
        let message = strip_class(text).trim();
        let mut position = idl_position(message);
        if position.is_none() {
            position = lines.next().and_then(jackson_position);
        }
        let place = position.unwrap_or((TextPosition::FILE, ColumnEncoding::Utf8));
        found = Some((message.to_owned(), place));
        break;
    }
    match (code, found) {
        (Some(0), None) => Ok(findings),
        (Some(0), Some(_)) => Err(ParseError::shape(TOOL, "exception with exit 0".to_owned())),
        (_, None) => Err(ParseError::shape(
            TOOL,
            format!("exit 1 without an exception: {}", excerpt(err)),
        )),
        (_, Some((message, (start, encoding)))) => {
            if message.is_empty() {
                return Err(ParseError::shape(
                    TOOL,
                    "exception without a message".to_owned(),
                ));
            }
            findings.push(finding(
                TOOL,
                first,
                "error".to_owned(),
                message,
                ToolSeverity::Error,
                start,
                encoding,
            ));
            Ok(findings)
        }
    }
}

#[must_use]
#[inline]
pub fn avdl_imports(source: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in source.lines() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        for part in line.split("import ").skip(1) {
            let Some((kind, rest)) = part.split_once(' ') else {
                continue;
            };
            if !matches!(kind, "idl" | "protocol" | "schema") {
                continue;
            }
            if let Some(path) = rest
                .trim_start()
                .strip_prefix('"')
                .and_then(|quoted| quoted.split_once('"'))
            {
                paths.push(path.0.to_owned());
            }
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "/s/a.avsc";

    fn parse(err: &str, code: Option<i32>) -> Result<Vec<FileFinding>, ParseError> {
        parse_avro(err.as_bytes(), code, &[FILE])
    }

    #[test]
    fn clean_run_has_no_findings() {
        let actual = parse("Input files to compile:\n  /s/a.avsc\n", Some(0i32)).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn undefined_name_reports_at_the_file() {
        let found = parse(
            "Exception in thread \"main\" org.apache.avro.AvroTypeException: Undefined schema: x.Nope\n\tat a.B(B.java:1)\n",
            Some(1i32),
        )
        .expect("finding");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, FILE);
        assert_eq!(found[0].finding.message, "Undefined schema: x.Nope");
        assert_eq!(found[0].finding.start, TextPosition::FILE);
    }

    #[test]
    fn json_error_uses_the_jackson_position() {
        let found = parse(
            "Exception in thread \"main\" org.apache.avro.SchemaParseException: com.fasterxml.jackson.core.JsonParseException: Unexpected character ('\"' (code 34)): was expecting comma\n at [Source: REDACTED; line: 2, column: 13]\n\tat x.Y(Y.java:1)\n",
            Some(1i32),
        )
        .expect("finding");
        assert_eq!(found[0].finding.start.line, 2);
        assert_eq!(found[0].finding.start.column, 13);
        assert!(found[0].finding.message.starts_with("Unexpected character"));
    }

    #[test]
    fn idl_error_turns_the_zero_based_column_into_a_position() {
        let found = parse(
            "Exception in thread \"main\" org.apache.avro.SchemaParseException: line 2:31 mismatched input '}'\n",
            Some(1i32),
        )
        .expect("finding");
        assert_eq!(found[0].finding.start.line, 2);
        assert_eq!(found[0].finding.start.column, 32);
        assert_eq!(found[0].finding.encoding, ColumnEncoding::Scalars);
    }

    #[test]
    fn idl_messages_that_are_no_exception_are_findings() {
        for (code, stderr, want) in [
            (
                0i32,
                "Warning: Line 3, char 5: Ignoring out-of-place documentation comment.\nDid you mean to use a multiline comment ( /* ... */ ) instead?\n",
                Some((
                    ToolSeverity::Warning,
                    3,
                    5,
                    "Ignoring out-of-place documentation comment. Did you mean to use a multiline comment ( /* ... */ ) instead?",
                )),
            ),
            (
                0i32,
                "Warning: base.avdl line 3, char 5: Ignoring out-of-place documentation comment.\nDid you mean to use a multiline comment ( /* ... */ ) instead?\n",
                None,
            ),
            (
                1i32,
                "Error: the IDL file does not contain a schema nor a protocol.\n",
                Some((
                    ToolSeverity::Error,
                    0,
                    0,
                    "the IDL file does not contain a schema nor a protocol.",
                )),
            ),
        ] {
            let found = parse(stderr, Some(code)).unwrap_or_else(|err| panic!("{stderr}: {err}"));
            let seen = found.first().map(|entry| {
                (
                    entry.finding.severity,
                    entry.finding.start.line,
                    entry.finding.start.column,
                    entry.finding.message.as_str(),
                )
            });
            assert_eq!(seen, want, "{stderr}");
        }
        assert!(parse("Warning: Line 3: x\n", Some(0i32)).err().is_some());
    }

    #[test]
    fn unreadable_failure_is_a_shape_error() {
        for stderr in [
            "garbage\n",
            "Error: Unable to access jarfile avro-tools.jar\n",
            "Error: Could not find or load main class org.apache.avro.tool.Main\nCaused by: java.lang.ClassNotFoundException: org.apache.avro.tool.Main\n",
            "Error: Could not create the Java Virtual Machine.\nError: A fatal exception has occurred. Program will exit.\n",
        ] {
            assert!(parse(stderr, Some(1i32)).err().is_some(), "{stderr}");
        }
        assert!(parse("", Some(1i32)).err().is_some());
        assert!(parse("", None).err().is_some());
        assert!(parse("", Some(2i32)).err().is_some());
        assert!(
            parse("Exception in thread \"main\" a.B: x\n", Some(0i32))
                .err()
                .is_some()
        );
    }

    #[test]
    fn imports_are_read_from_the_source() {
        let source = "protocol P { import schema \"base.avsc\"; }\nimport idl \"../x.avdl\";\n// import idl \"no.avdl\";\n";
        assert_eq!(avdl_imports(source), vec!["base.avsc", "../x.avdl"]);
    }
}
