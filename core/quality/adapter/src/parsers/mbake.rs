use super::common::{
    FileFinding, ParseError, as_text, code_name, digits, finding, known_native, unformatted_file,
};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "mbake";

const EXIT_ERRORS: i32 = 2;

#[inline]
pub fn parse_mbake(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let out = as_text(TOOL, stdout)?;
    let err = as_text(TOOL, stderr)?;

    let mut dirty: Vec<&str> = Vec::new();
    let mut failures: Vec<FileFinding> = Vec::new();
    for line in out.lines().chain(err.lines()) {
        let trimmed = line.trim_end();
        if trimmed.trim().is_empty()
            || trimmed.starts_with("Summary: Processed ")
            || trimmed.starts_with('\u{2713}')
        {
            continue;
        }
        if let Some(path) = trimmed.strip_prefix("Would reformat: ") {
            let file = known_native(TOOL, files, path)?;
            if !dirty.contains(&file) {
                dirty.push(file);
            }
            continue;
        }
        if unnumbered_warning(files, trimmed) {
            continue;
        }
        if let Some((file, number, rest)) = located(files, trimmed) {
            if rest.starts_with("Warning: ") {
                continue;
            }
            if let Some(message) = rest.strip_prefix("Error: ") {
                failures.push(finding(
                    TOOL,
                    file,
                    String::new(),
                    message.to_owned(),
                    ToolSeverity::Error,
                    TextPosition {
                        column: 1,
                        line: number,
                    },
                    ColumnEncoding::Scalars,
                ));
                continue;
            }
        }
        return Err(ParseError::shape(
            TOOL,
            format!("unrecognized output line: {trimmed}"),
        ));
    }

    let is_expected = match code {
        Some(0i32) => dirty.is_empty(),
        Some(1i32) => !dirty.is_empty(),
        Some(EXIT_ERRORS) => !failures.is_empty(),
        _ => false,
    };
    if !is_expected {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "unexpected exit {} with {} unformatted files and {} errors",
                code_name(code),
                dirty.len(),
                failures.len()
            ),
        ));
    }
    let mut findings: Vec<FileFinding> = dirty
        .into_iter()
        .map(|file| unformatted_file(TOOL, file))
        .collect();
    findings.extend(failures);
    Ok(findings)
}

fn unnumbered_warning(files: &[&str], text: &str) -> bool {
    files.iter().any(|file| {
        text.strip_prefix(file)
            .is_some_and(|rest| rest.starts_with(": Warning: "))
    })
}

fn located<'input, 'line>(
    files: &[&'input str],
    text: &'line str,
) -> Option<(&'input str, u64, &'line str)> {
    files.iter().find_map(|file| {
        let (number, rest) = text
            .strip_prefix(file)?
            .strip_prefix(':')?
            .split_once(": ")?;
        Some((*file, digits(number)?, rest))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 3] = ["/w/Makefile", "/w/b.mk", "/w/sp ace/c.mk"];
    const CLEAN: &str = "\nSummary: Processed 3 files\n\u{2713} All files are properly formatted\n";
    const DIRTY: &str = "/w/Makefile:1: Warning: Consider adding .PHONY declaration for targets: foo\nWould reformat: /w/Makefile\nWould reformat: /w/sp ace/c.mk\n\nSummary: Processed 3 files\n\u{2713} Files would be reformatted\n";

    #[test]
    fn clean_run_has_no_findings() {
        let summary = parse_mbake(CLEAN.as_bytes(), b"", Some(0i32), &FILES).expect("ok");
        assert!(summary.is_empty(), "{summary:?}");
        let empty = parse_mbake(b"", b"", Some(0i32), &FILES).expect("ok");
        assert!(empty.is_empty(), "{empty:?}");
    }

    #[test]
    fn unformatted_files_are_reported_by_name_and_advisories_are_skipped() {
        let findings = parse_mbake(DIRTY.as_bytes(), b"", Some(1i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "/w/Makefile");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        assert_eq!(findings[1].file, "/w/sp ace/c.mk");
    }

    #[test]
    fn advisories_alone_are_clean() {
        let out = "/w/b.mk:3: Warning: Missing final newline\n/w/b.mk: Warning: Line 570: Possible typo in assignment operator\n";
        let actual = parse_mbake(out.as_bytes(), b"", Some(0i32), &FILES).expect("ok");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn an_error_with_a_line_is_a_finding_beside_the_unformatted_files() {
        const DUPLICATE: &str = "Duplicate target 'all' defined at lines 2 and 5. Second definition will override the first.";
        const NO_TAB: &str = "Missing required tab separator in recipe line";
        let cases = [
            (
                format!("/w/Makefile:5: Error: {DUPLICATE}\n"),
                2i32,
                vec![("/w/Makefile", 5u64, DUPLICATE)],
            ),
            (
                format!("/w/sp ace/c.mk:2: Error: {NO_TAB}\nWould reformat: /w/sp ace/c.mk\n"),
                1i32,
                vec![
                    ("/w/sp ace/c.mk", 0u64, "file is not formatted"),
                    ("/w/sp ace/c.mk", 2u64, NO_TAB),
                ],
            ),
            (
                format!(
                    "/w/Makefile:5: Error: {DUPLICATE}\nWould reformat: /w/b.mk\n\nSummary: Processed 3 files\n\u{2713} Files would be reformatted\n"
                ),
                2i32,
                vec![
                    ("/w/b.mk", 0u64, "file is not formatted"),
                    ("/w/Makefile", 5u64, DUPLICATE),
                ],
            ),
            (
                format!("/w/b.mk:2: Error: {NO_TAB}\n"),
                0i32,
                vec![("/w/b.mk", 2u64, NO_TAB)],
            ),
        ];
        for (out, code, want) in cases {
            let found = parse_mbake(out.as_bytes(), b"", Some(code), &FILES).expect("ok");
            let got: Vec<(&str, u64, &str)> = found
                .iter()
                .map(|item| {
                    (
                        item.file.as_str(),
                        item.finding.start.line,
                        item.finding.message.as_str(),
                    )
                })
                .collect();
            assert_eq!(got, want, "{out}");
        }
    }

    #[test]
    fn an_error_without_a_line_or_with_the_wrong_exit_stays_a_failure() {
        for (out, code) in [
            ("/w/Makefile: Error: Error in rule phony: boom\n", 2i32),
            ("/w/Makefile:x: Error: boom\n", 2i32),
            ("/w/other.mk:2: Error: boom\n", 2i32),
            ("/w/Makefile:2: Error: boom\nFatal error: boom\n", 2i32),
            ("/w/Makefile:2: Error: boom\n", 1i32),
            ("/w/Makefile:2: Error: boom\n", 3i32),
        ] {
            assert!(
                parse_mbake(out.as_bytes(), b"", Some(code), &FILES).is_err(),
                "{out}"
            );
        }
    }

    #[test]
    fn anything_else_is_an_error() {
        let missing = format!("{DIRTY}Error: File not found: /w/x.mk\n");
        assert!(
            parse_mbake(missing.as_bytes(), b"", Some(2i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_mbake(missing.as_bytes(), b"", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        let config =
            b"Error: Configuration file not found at /w/.bake.toml.\nHint: Run bake init\n";
        assert!(parse_mbake(config, b"", Some(1i32), &FILES).err().is_some());
        assert!(parse_mbake(b"", config, Some(0i32), &FILES).err().is_some());
        assert!(parse_mbake(b"", b"", Some(1i32), &FILES).err().is_some());
        assert!(
            parse_mbake(DIRTY.as_bytes(), b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_mbake(DIRTY.as_bytes(), b"", Some(2i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_mbake(b"", b"", None, &FILES).err().is_some());
        assert!(
            parse_mbake(b"Would reformat: /w/other.mk\n", b"", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_mbake(
                b"Traceback (most recent call last):\n",
                b"",
                Some(1i32),
                &FILES
            )
            .err()
            .is_some()
        );
        assert!(
            parse_mbake(b"/w/other.mk:1: Warning: x\n", b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_mbake(b"/w/other.mk: Warning: x\n", b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_mbake(&[0xff], b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
    }
}
