use quality_finding::ToolSeverity;
use quality_finding::{ColumnEncoding, TextPosition};

use quality_finding::common::{
    FileFinding, ParseError, as_text, code_name, excerpt, finding, rewrite_format,
};

const TOOL: &str = "perltidy";

#[inline]
pub fn parse_perltidy(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    input: &[u8],
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    let _unused = as_text(TOOL, input)?;
    let stderr = as_text(TOOL, stderr)?;
    match code {
        Some(2) => Ok(vec![syntax_finding(stderr, file)]),
        Some(0) => rewrite_format(TOOL, stdout, code, input, file),
        other => Err(ParseError::Shape {
            detail: format!(
                "exit {} (want 0 or 2): {}",
                code_name(other),
                excerpt(stderr)
            ),
            tool: TOOL,
        }),
    }
}

fn syntax_finding(stderr: &str, file: &str) -> FileFinding {
    let mut first = None;
    for line in stderr.lines() {
        let Some(rest) = line
            .strip_prefix(file)
            .and_then(|rest| rest.strip_prefix(':'))
        else {
            continue;
        };
        let Some((row, message)) = rest.split_once(": ") else {
            continue;
        };
        if let Ok(row) = row.parse::<u64>()
            && row > 0
        {
            first = Some((row, message.trim().to_owned()));
            break;
        }
    }
    let (row, message) = first.unwrap_or_else(|| {
        (
            0,
            format!("perltidy could not parse the file: {}", excerpt(stderr)),
        )
    });
    finding(
        TOOL,
        file,
        "syntax".to_owned(),
        message,
        ToolSeverity::Error,
        TextPosition {
            line: row,
            column: 1,
        },
        ColumnEncoding::Utf8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use quality_finding::Place;

    const FILE: &str = "/s/a.pm";
    const TIDY: &[u8] = b"sub f {\n    return 1;\n}\n1;\n";
    const UNTIDY: &[u8] = b"sub  f{\nreturn   1}\n1;\n";
    const BROKEN: &[u8] = b"sub f { my $x = (1;\n";
    const BROKEN_STDERR: &[u8] = b"/s/a.pm: Begin Error Output Stream\n/s/a.pm:1: final indentation level: 2\n/s/a.pm:1: Formatting will be skipped because level error '2' exceeds -maxle=1; use -maxle=-1 to force formatting\n/s/a.pm: \n/s/a.pm: Final nesting depth of '{'s is 1\n/s/a.pm:1: To save a full .LOG file rerun with -g\n";

    fn run(
        stdout: &[u8],
        stderr: &[u8],
        code: i32,
        input: &[u8],
    ) -> Result<Vec<FileFinding>, ParseError> {
        parse_perltidy(stdout, stderr, Some(code), input, FILE)
    }

    #[test]
    fn perltidy_is_clean_when_output_matches_input() {
        let actual = run(TIDY, b"", 0, TIDY).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        let blank = run(b"", b"", 0, b"").expect("parsed");
        assert!(blank.is_empty(), "{blank:?}");
    }

    #[test]
    fn perltidy_reports_a_file_whose_formatted_output_differs() {
        let findings = run(TIDY, b"", 0, UNTIDY).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, FILE);
        assert_eq!(findings[0].finding.message, "file is not formatted");
    }

    #[test]
    fn perltidy_reports_a_syntax_error_at_the_first_numbered_stderr_line() {
        let findings = run(BROKEN, BROKEN_STDERR, 2, BROKEN).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "syntax");
        assert_eq!(findings[0].finding.start.line, 1);
        assert_eq!(findings[0].finding.message, "final indentation level: 2");
    }

    #[test]
    fn perltidy_reports_a_syntax_error_with_unparseable_stderr_on_the_file() {
        let findings = run(BROKEN, b"boom\n", 2, BROKEN).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.place(), Place::File);
    }

    #[test]
    fn perltidy_that_stopped_early_is_an_error_with_its_reason() {
        for (stdout, input) in [(&b""[..], &b""[..]), (TIDY, TIDY), (b"", UNTIDY)] {
            let error = run(stdout, b"Error on command line\n", 1, input).expect_err("exit 1");
            assert!(
                error.to_string().contains("Error on command line"),
                "{error}"
            );
        }
    }

    #[test]
    fn perltidy_fails_closed_on_anything_it_does_not_know() {
        assert!(run(TIDY, b"", 3, TIDY).err().is_some());
        assert!(parse_perltidy(TIDY, b"", None, TIDY, FILE).err().is_some());
        assert!(run(b"", b"", 0, UNTIDY).err().is_some());
        assert!(run(TIDY, b"", 0, &[0xff]).err().is_some());
        assert!(run(&[0xff], b"", 0, TIDY).err().is_some());
        assert!(run(TIDY, &[0xff], 0, TIDY).err().is_some());
    }
}
