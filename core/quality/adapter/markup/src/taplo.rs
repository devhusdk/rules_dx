use quality_finding::ToolSeverity;
use quality_finding::common::{
    FileFinding, ParseError, code_name, excerpt, finding, known, missing, unformatted_file,
};
use quality_finding::{ColumnEncoding, TextPosition};

const TOOL: &str = "taplo";

const SUMMARIES: &[&str] = &[
    "some files were not formatted due to syntax errors",
    "some files were not properly formatted",
    "some files were not valid",
];

struct TaploBlock {
    column: u64,
    file: String,
    line: u64,
    message: String,
}

fn taplo_blocks(stderr: &str) -> Result<Vec<TaploBlock>, ParseError> {
    let mut blocks: Vec<TaploBlock> = Vec::new();
    let mut pending: Option<String> = None;
    let mut open: Option<usize> = None;
    for line in stderr.lines() {
        let trimmed = line.trim_start();
        if let Some(opener) = trimmed.strip_prefix("error:") {
            pending = Some(opener.trim().to_owned());
            open = None;
            continue;
        }
        if let Some((_, after)) = trimmed.split_once("\u{250c}\u{2500} ") {
            let location = after.trim();
            let (path, line_no, column) = taplo_location(location)?;
            let base = pending.clone().ok_or_else(|| ParseError::Shape {
                detail: format!("location without an error opener: {location}"),
                tool: TOOL,
            })?;
            blocks.push(TaploBlock {
                column,
                file: path.to_owned(),
                line: line_no,
                message: base,
            });
            open = Some(blocks.len() - 1);
            continue;
        }
        if trimmed.starts_with("ERROR ") || trimmed.starts_with("INFO ") {
            open = None;
            continue;
        }
        if let Some(index) = open {
            let caret = line.rsplit('^').next().ok_or_else(|| ParseError::Shape {
                detail: "caret detail vanished mid-line".to_owned(),
                tool: TOOL,
            })?;
            let detail = caret.trim();
            if !detail.is_empty() && !detail.contains('\u{2502}') && !detail.contains('\u{2500}') {
                if let Some(block) = blocks.get_mut(index)
                    && !block.message.ends_with(detail)
                {
                    block.message.push_str(": ");
                    block.message.push_str(detail);
                }
                open = None;
            }
        }
    }
    Ok(blocks)
}

fn add_logged_errors(
    stderr: &str,
    files: &[&str],
    findings: &mut Vec<FileFinding>,
) -> Result<(), ParseError> {
    for line in stderr.lines() {
        let Some(logged) = line.trim().strip_prefix("ERROR ") else {
            continue;
        };
        let text = if logged.starts_with("taplo:") {
            logged.split_once(": ").map_or(logged, |(_, rest)| rest)
        } else {
            logged
        };
        if let Some(reason) = text.strip_prefix("operation failed error=") {
            if !SUMMARIES.contains(&reason) {
                return Err(ParseError::shape(TOOL, reason));
            }
            continue;
        }
        if text.starts_with("the file is not properly formatted") {
            continue;
        }
        let invalid = text
            .strip_prefix("invalid file error=")
            .and_then(|rest| rest.rsplit_once(" path="));
        let (file, message) = if let Some((reason, path)) = invalid {
            let spelled = path.trim_matches('"').replace("\\\\", "\\");
            let file = known(TOOL, files, &spelled)?;
            if findings.iter().any(|found| found.file == file) {
                continue;
            }
            (file, reason)
        } else if let Some(first) = files.first() {
            (*first, text)
        } else {
            return Err(ParseError::shape(TOOL, text));
        };
        findings.push(finding(
            TOOL,
            file,
            String::new(),
            message.to_owned(),
            ToolSeverity::Error,
            TextPosition::FILE,
            ColumnEncoding::Scalars,
        ));
    }
    Ok(())
}

fn taplo_location(location: &str) -> Result<(&str, u64, u64), ParseError> {
    let (rest, column_text) = location
        .rsplit_once(':')
        .ok_or_else(|| missing(TOOL, "error location", location))?;
    let (path, line_text) = rest
        .rsplit_once(':')
        .ok_or_else(|| missing(TOOL, "error location", location))?;
    match (
        path.is_empty(),
        line_text.parse::<u64>(),
        column_text.parse::<u64>(),
    ) {
        (false, Ok(line), Ok(column)) => Ok((path, line, column)),
        _ => Err(ParseError::Shape {
            detail: format!("malformed error location: {location}"),
            tool: TOOL,
        }),
    }
}

#[inline]
pub fn parse_taplo_lint(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let stderr_text = core::str::from_utf8(stderr).map_err(|err| ParseError::Shape {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    if let Some(line) = stderr_text
        .lines()
        .find(|line| line.contains("load_config: invalid configuration file"))
    {
        return Err(ParseError::shape(TOOL, line.trim()));
    }
    let mut findings = Vec::new();
    for block in taplo_blocks(stderr_text)? {
        let checked = known(TOOL, files, &block.file)?;
        findings.push(finding(
            TOOL,
            checked,
            String::new(),
            block.message,
            ToolSeverity::Error,
            TextPosition {
                line: block.line,
                column: block.column,
            },
            ColumnEncoding::Scalars,
        ));
    }
    add_logged_errors(stderr_text, files, &mut findings)?;
    let shaped = match code {
        Some(0i32) => true,
        Some(1i32) => !findings.is_empty(),
        _ => false,
    };
    if !shaped {
        return Err(ParseError::Shape {
            detail: format!(
                "exit {} with {} errors: {}",
                code_name(code),
                findings.len(),
                excerpt(stderr_text)
            ),
            tool: TOOL,
        });
    }
    Ok(findings)
}

#[inline]
pub fn parse_taplo_format_check(
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings = parse_taplo_lint(stderr, Some(0i32), files)?;
    if code == Some(0i32) {
        return Ok(findings);
    }
    if code != Some(1i32) {
        return Err(ParseError::Shape {
            detail: format!("exit {} is not a format check result", code_name(code)),
            tool: TOOL,
        });
    }
    if files
        .iter()
        .all(|file| findings.iter().any(|found| found.file == *file))
    {
        return Ok(findings);
    }
    match *files {
        [only] => {
            let checked = known(TOOL, files, only)?;
            findings.push(unformatted_file(TOOL, checked));
            Ok(findings)
        }
        _ => Err(ParseError::Shape {
            detail: format!(
                "exit {} across {} files names no file for every input",
                code_name(code),
                files.len()
            ),
            tool: TOOL,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAPLO_DIRTY_STDERR: &str = " INFO taplo:lint_files:collect_files: found files\nerror: invalid TOML\n  \u{250c}\u{2500} /s/dirty.toml:2:5\n  \u{2502}  \n2 \u{2502}   b = \n  \u{2502} \u{256d}\u{2500}\u{2500}\u{2500}\u{2500}^\n3 \u{2502} \u{2502} \n  \u{2502} \u{2570}^ expected value\n\nERROR taplo:lint_files: invalid file error=syntax errors found path=\"/s/dirty.toml\"\nERROR operation failed error=some files were not valid\n";

    #[test]
    fn taplo_lint_reports_blocks_with_caret_detail() {
        let findings = parse_taplo_lint(
            TAPLO_DIRTY_STDERR.as_bytes(),
            Some(1i32),
            &["/s/dirty.toml"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/dirty.toml");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            findings[0].finding.start,
            TextPosition { line: 2, column: 5 }
        );
        assert_eq!(findings[0].finding.message, "invalid TOML: expected value");
        let actual =
            parse_taplo_lint(b" INFO collect\n", Some(0i32), &["/s/clean.toml"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(
            parse_taplo_lint(b" INFO collect\n", Some(1i32), &["/s/clean.toml"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn taplo_format_check_adds_unformatted_files() {
        let stderr = b" INFO collect\nERROR taplo:format_files: the file is not properly formatted path=\"/s/fmt.toml\"\n";
        let unformatted =
            parse_taplo_format_check(stderr, Some(1i32), &["/s/fmt.toml"]).expect("parsed");
        assert_eq!(unformatted.len(), 1);
        assert_eq!(unformatted[0].file, "/s/fmt.toml");
        assert_eq!(unformatted[0].finding.message, "file is not formatted");
        assert_eq!(unformatted[0].finding.severity, ToolSeverity::Warning);
        let findings = parse_taplo_format_check(
            TAPLO_DIRTY_STDERR.as_bytes(),
            Some(1i32),
            &["/s/dirty.toml"],
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            parse_taplo_format_check(b" INFO collect\n", Some(0_i32), &["/s/fmt.toml"])
                .expect("parsed"),
            []
        );
        assert!(
            parse_taplo_format_check(b" INFO collect\n", Some(1i32), &["/s/a.toml", "/s/b.toml"])
                .err()
                .is_some()
        );
        for code in [None, Some(2i32), Some(-1i32)] {
            assert!(
                parse_taplo_format_check(b" INFO collect\n", code, &["/s/fmt.toml"])
                    .err()
                    .is_some()
            );
        }
    }

    #[test]
    fn taplo_format_check_mixed_batch_defers_to_per_file_recheck() {
        let marker = b" INFO collect\nERROR taplo:format_files: the file is not properly formatted path=\"/s/fmt.toml\"\nERROR operation failed error=some files were not properly formatted\n";
        let mixed = [TAPLO_DIRTY_STDERR.as_bytes(), &marker[..]].concat();
        assert!(
            parse_taplo_format_check(&mixed, Some(1i32), &["/s/dirty.toml", "/s/fmt.toml"])
                .err()
                .is_some()
        );
        let both = [
            TAPLO_DIRTY_STDERR.as_bytes(),
            TAPLO_DIRTY_STDERR
                .replace("dirty.toml", "other.toml")
                .as_bytes(),
        ]
        .concat();
        let findings =
            parse_taplo_format_check(&both, Some(1i32), &["/s/dirty.toml", "/s/other.toml"])
                .expect("parsed");
        assert_eq!(findings.len(), 2);
    }

    #[test]
    fn taplo_loses_no_logged_error() {
        const FILES: [&str; 2] = ["/s/a.toml", "/s/dirty.toml"];
        const BLOCK: (&str, u64, &str) = ("/s/dirty.toml", 2, "invalid TOML: expected value");
        for (code, stderr, want) in [
            (
                1i32,
                format!(
                    "ERROR taplo:lint_files: invalid file error=stream did not contain valid UTF-8 path=\"/s/a.toml\"\n{TAPLO_DIRTY_STDERR}"
                ),
                Some(vec![
                    BLOCK,
                    ("/s/a.toml", 0, "stream did not contain valid UTF-8"),
                ]),
            ),
            (
                0i32,
                "ERROR taplo:lint_files:lint_file: invalid schema directive error=relative URL without a base\n".to_owned(),
                Some(vec![(
                    "/s/a.toml",
                    0,
                    "invalid schema directive error=relative URL without a base",
                )]),
            ),
            (
                1i32,
                format!(
                    "{TAPLO_DIRTY_STDERR}ERROR operation failed error=invalid key pattern: expected a key\n"
                ),
                None,
            ),
            (101i32, TAPLO_DIRTY_STDERR.to_owned(), None),
        ] {
            let found = parse_taplo_lint(stderr.as_bytes(), Some(code), &FILES).ok();
            let seen = found.as_ref().map(|all| {
                all.iter()
                    .map(|entry| {
                        (
                            entry.file.as_str(),
                            entry.finding.start.line,
                            entry.finding.message.as_str(),
                        )
                    })
                    .collect::<Vec<_>>()
            });
            assert_eq!(seen, want, "{stderr}");
        }
        assert!(
            parse_taplo_format_check(
                b"ERROR operation failed error=invalid key pattern: expected a key\n",
                Some(1i32),
                &["/s/a.toml"]
            )
            .err()
            .is_some()
        );
    }

    #[test]
    fn taplo_fails_when_it_cannot_load_its_config() {
        for stderr in [
            " WARN taplo:load_config: invalid configuration file error=invalid key\n",
            " WARN taplo:format_files:load_config: invalid configuration file error=invalid key\n",
        ] {
            let lint = parse_taplo_lint(stderr.as_bytes(), Some(0i32), &["/s/a.toml"]);
            assert!(lint.is_err(), "{stderr}");
            let format = parse_taplo_format_check(stderr.as_bytes(), Some(0i32), &["/s/a.toml"]);
            assert!(format.is_err(), "{stderr}");
        }
    }

    #[test]
    fn taplo_rejects_orphan_blocks_bad_locations_and_bytes() {
        assert!(
            parse_taplo_lint(
                "  \u{250c}\u{2500} /s/x.toml:1:5\n".as_bytes(),
                Some(1i32),
                &["/s/x.toml"]
            )
            .err()
            .is_some()
        );
        assert!(
            parse_taplo_lint(
                "error: bad\n  \u{250c}\u{2500} /s/x.toml:a:b\n".as_bytes(),
                Some(1i32),
                &["/s/x.toml"]
            )
            .err()
            .is_some()
        );
        assert!(
            parse_taplo_lint(b"\xff", Some(1i32), &["/s/x.toml"])
                .err()
                .is_some()
        );
        assert!(
            parse_taplo_format_check(b"\xff", Some(1i32), &["/s/x.toml"])
                .err()
                .is_some()
        );
    }
}
