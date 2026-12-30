use super::common::{FileFinding, ParseError, require_error, severity_finding};
use crate::{TextPosition, ToolSeverity};

const TOOL: &str = "perlc";

const SECTION: &str = "dx-perlc: ";

const TRAILERS: [&str; 3] = [
    "BEGIN failed--compilation aborted",
    "BEGIN not safe after errors--compilation aborted",
    "Compilation failed in require",
];

struct Located<'line> {
    file: &'line str,
    line: u64,
    message: String,
}

struct Section<'log> {
    failed: bool,
    lines: Vec<&'log str>,
    source: &'log str,
}

fn located(text: &str) -> Option<Located<'_>> {
    text.match_indices(" at ").find_map(|(index, separator)| {
        let after = text.get(index.checked_add(separator.len())?..)?;
        let (file, position) = after.split_once(" line ")?;
        let digits = position
            .find(|character: char| !character.is_ascii_digit())
            .unwrap_or(position.len());
        let (number, tail) = position.split_at_checked(digits)?;
        if !(tail.starts_with('.') || tail.starts_with(',')) {
            return None;
        }
        let mut message = text.get(..index)?.to_owned();
        if tail.starts_with(", near ") {
            message.push_str(tail);
        }
        Some(Located {
            file: file.strip_prefix("./").unwrap_or(file),
            line: number.parse().ok()?,
            message,
        })
    })
}

fn sections(text: &str) -> Vec<Section<'_>> {
    let mut found: Vec<Section<'_>> = Vec::new();
    for line in text.lines() {
        let header = line
            .strip_prefix(SECTION)
            .and_then(|rest| rest.split_once(' '));
        match (header, found.last_mut()) {
            (Some((status, source)), _) => found.push(Section {
                failed: status != "0",
                lines: Vec::new(),
                source,
            }),
            (None, Some(section)) => section.lines.push(line),
            (None, None) => {}
        }
    }
    found
}

fn section_findings(section: &Section<'_>, files: &[&str]) -> Vec<FileFinding> {
    let severity = if section.failed {
        ToolSeverity::Error
    } else {
        ToolSeverity::Warning
    };
    let at = |file: &str, line: u64, message: &str| {
        severity_finding(
            TOOL,
            file,
            severity,
            TextPosition { line, column: 0 },
            message,
        )
    };
    let owned: Vec<Located<'_>> = section
        .lines
        .iter()
        .filter_map(|line| located(line))
        .filter(|found| files.contains(&found.file))
        .collect();
    let is_trailer = |message: &str| TRAILERS.iter().any(|trailer| message.starts_with(trailer));
    let found: Vec<FileFinding> = owned
        .iter()
        .filter(|found| !is_trailer(&found.message))
        .map(|found| at(found.file, found.line, &found.message))
        .collect();
    if !found.is_empty() || !section.failed {
        return found;
    }
    let cause = section
        .lines
        .iter()
        .copied()
        .find(|line| !line.trim().is_empty() && !is_trailer(line))
        .unwrap_or("perl -c failed without output");
    vec![match owned.last() {
        Some(trailer) => at(trailer.file, trailer.line, cause),
        None => severity_finding(TOOL, section.source, severity, TextPosition::FILE, cause),
    }]
}

#[inline]
pub fn parse_perlc(
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = String::from_utf8_lossy(output);
    let mut found: Vec<FileFinding> = Vec::new();
    for finding in sections(&text)
        .iter()
        .flat_map(|section| section_findings(section, files))
    {
        if !found.contains(&finding) {
            found.push(finding);
        }
    }
    require_error(TOOL, &found, code, &text)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Place;

    const FILES: [&str; 2] = ["lib/A.pm", "lib/B.pm"];

    fn reported(text: &str, code: i32) -> Vec<(String, u64, ToolSeverity, String)> {
        parse_perlc(text.as_bytes(), Some(code), &FILES)
            .expect("parsed")
            .into_iter()
            .map(|found| {
                (
                    found.file,
                    found.finding.start.line,
                    found.finding.severity,
                    found.finding.message,
                )
            })
            .collect()
    }

    fn finding(
        file: &str,
        line: u64,
        severity: ToolSeverity,
        message: &str,
    ) -> (String, u64, ToolSeverity, String) {
        (file.to_owned(), line, severity, message.to_owned())
    }

    #[test]
    fn perlc_reads_the_messages_of_each_compiled_source() {
        use ToolSeverity::{Error, Warning};
        for (log, code, expected) in [
            ("dx-perlc: 0 lib/A.pm\nlib/A.pm syntax OK\n", 0i32, vec![]),
            (
                "dx-perlc: 0 lib/A.pm\nName \"main::x\" used only once: possible typo at ./lib/A.pm line 3.\nlib/A.pm syntax OK\n",
                0i32,
                vec![finding(
                    "lib/A.pm",
                    3,
                    Warning,
                    "Name \"main::x\" used only once: possible typo",
                )],
            ),
            (
                "dx-perlc: 1 lib/A.pm\nGlobal symbol \"$y\" requires explicit package name at lib/A.pm line 4.\nsyntax error at lib/A.pm line 5, near \"foo(\"\nlib/A.pm had compilation errors.\n",
                1i32,
                vec![
                    finding(
                        "lib/A.pm",
                        4,
                        Error,
                        "Global symbol \"$y\" requires explicit package name",
                    ),
                    finding("lib/A.pm", 5, Error, "syntax error, near \"foo(\""),
                ],
            ),
            (
                "dx-perlc: 1 lib/A.pm\nCan't locate No/Such.pm in @INC (@INC entries checked: .) at lib/A.pm line 2.\nBEGIN failed--compilation aborted at lib/A.pm line 2.\n",
                1i32,
                vec![finding(
                    "lib/A.pm",
                    2,
                    Error,
                    "Can't locate No/Such.pm in @INC (@INC entries checked: .)",
                )],
            ),
            (
                "dx-perlc: 1 lib/A.pm\nboom at dep/C.pm line 9.\nCompilation failed in require at lib/A.pm line 6.\nBEGIN failed--compilation aborted at lib/A.pm line 6.\n",
                1i32,
                vec![finding("lib/A.pm", 6, Error, "boom at dep/C.pm line 9.")],
            ),
            (
                "dx-perlc: 0 lib/A.pm\nold at dep/C.pm line 9.\nlib/A.pm syntax OK\n",
                0i32,
                vec![],
            ),
        ] {
            assert_eq!(reported(log, code), expected, "{log}");
        }
    }

    #[test]
    fn perlc_reports_a_message_that_two_sources_load_once() {
        let log = "dx-perlc: 0 lib/A.pm\nodd at lib/B.pm line 2.\ndx-perlc: 0 lib/B.pm\nodd at lib/B.pm line 2.\n";
        assert_eq!(reported(log, 0).len(), 1);
    }

    #[test]
    fn perlc_shows_a_failure_without_a_line_on_the_compiled_source() {
        let found = parse_perlc(
            b"dx-perlc: 1 lib/B.pm\n\"-T\" is on the #! line\n",
            Some(1i32),
            &FILES,
        )
        .expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "lib/B.pm");
        assert_eq!(found[0].finding.place(), Place::File);
    }

    #[test]
    fn perlc_fails_closed_without_a_compiled_source() {
        let empty = parse_perlc(b"", Some(1i32), &FILES).unwrap_err();
        assert!(empty.to_string().contains("perlc"), "{empty}");
        let died = parse_perlc(b"driver died\n", Some(1i32), &FILES).unwrap_err();
        assert!(died.to_string().contains("driver died"), "{died}");
    }
}
