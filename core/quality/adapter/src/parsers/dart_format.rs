//! Parser for dart format output.

use super::common::same_drive_path;
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

use super::common::{FileFinding, ParseError, as_text, code_name, finding, known, unformatted_at};

const TOOL: &str = "dart";

const CHANGED: &str = "Changed ";
const PARSE_FAILURE: &str = "Could not format because the source could not be parsed:";

/// Parses dart format.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_dart_format(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let out = as_text(TOOL, stdout)?;
    let err = as_text(TOOL, stderr)?;
    let mut changed: Vec<&str> = Vec::new();
    let mut summary = None;
    for line in out.lines() {
        if let Some(path) = line.strip_prefix(CHANGED) {
            let path = known(TOOL, files, path)?;
            if !changed.contains(&path) {
                changed.push(path);
            }
        } else if let Some(counts) = summary_counts(line)
            && summary.replace(counts).is_some()
        {
            return Err(shape("more than one summary line"));
        }
    }
    let Some((formatted, reported)) = summary else {
        return Err(shape(&format!(
            "exit {} without a summary line",
            code_name(code)
        )));
    };
    if reported != changed.len() {
        return Err(shape(&format!(
            "summary counts {reported} changed files but {} were listed",
            changed.len()
        )));
    }
    let errors = syntax_errors(err, files)?;
    let mut failed: Vec<&str> = Vec::new();
    for error in &errors {
        if !failed.contains(&error.file.as_str()) {
            failed.push(error.file.as_str());
        }
    }
    match code {
        Some(0_i32) if changed.is_empty() && errors.is_empty() => {}
        Some(1_i32) if !changed.is_empty() && errors.is_empty() => {}
        Some(65_i32) if !errors.is_empty() => {}
        _ => {
            return Err(shape(&format!(
                "exit {} with {} changed files and {} syntax errors",
                code_name(code),
                changed.len(),
                errors.len()
            )));
        }
    }
    if formatted + failed.len() != files.len() {
        return Err(shape(&format!(
            "{formatted} files formatted and {} unparsable of {} checked",
            failed.len(),
            files.len()
        )));
    }
    let mut findings: Vec<FileFinding> = changed
        .into_iter()
        .map(|file| unformatted_at(TOOL, file, 1, 1, ColumnEncoding::Scalars))
        .collect();
    findings.extend(errors);
    Ok(findings)
}

fn shape(detail: &str) -> ParseError {
    ParseError::shape(TOOL, detail.to_owned())
}

fn summary_counts(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("Formatted ")?;
    if rest.starts_with("no files") {
        return Some((0, 0));
    }
    let (count, rest) = rest.split_once(' ')?;
    let rest = rest
        .strip_prefix("files (")
        .or_else(|| rest.strip_prefix("file ("))?;
    let (changed, _) = rest.split_once(" changed)")?;
    Some((count.parse().ok()?, changed.parse().ok()?))
}

fn syntax_errors(stderr: &str, files: &[&str]) -> Result<Vec<FileFinding>, ParseError> {
    let mut out = Vec::new();
    for line in stderr.lines() {
        let Some(rest) = line.strip_prefix("line ") else {
            continue;
        };
        let Some((position, tail)) = rest.split_once(" of ") else {
            continue;
        };
        let Some((row, column)) = position.split_once(", column ") else {
            continue;
        };
        let (Ok(row), Ok(column)) = (row.parse::<u64>(), column.parse::<u64>()) else {
            continue;
        };
        let Some((path, message)) = split_path(tail, files) else {
            return Err(ParseError::UnknownFile {
                tool: TOOL,
                path: tail.split(": ").next().unwrap_or(tail).to_owned(),
            });
        };
        out.push(finding(
            TOOL,
            path,
            "syntax".to_owned(),
            message.trim().to_owned(),
            ToolSeverity::Error,
            TextPosition { line: row, column },
            ColumnEncoding::Scalars,
        ));
    }
    if out.is_empty() && stderr.contains(PARSE_FAILURE) {
        return Err(shape("parse failure without a located error"));
    }
    Ok(out)
}

fn split_path<'input>(
    text: &'input str,
    files: &[&'input str],
) -> Option<(&'input str, &'input str)> {
    let (spelled, message) = text.split_once(": ")?;
    let tail = {
        let mut rest = spelled;
        while let Some(next) = rest.strip_prefix("../") {
            rest = next;
        }
        rest
    };
    let exact = files
        .iter()
        .copied()
        .find(|file| same_drive_path(file, spelled));
    let found = exact.or_else(|| {
        let mut hits = files.iter().copied().filter(|file| {
            !tail.is_empty()
                && (*file == tail
                    || file
                        .strip_suffix(tail)
                        .is_some_and(|head| head.ends_with('/')))
        });
        let first = hits.next()?;
        hits.next().is_none().then_some(first)
    });
    found.map(|file| (file, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 3] = ["/s/dirty.dart", "/s/clean.dart", "/s/bad.dart"];
    const DIRTY: &str = "Changed /s/dirty.dart\nFormatted 2 files (1 changed) in 0.01 seconds.\n";
    const CLEAN: &str = "Formatted 3 files (0 changed) in 0.01 seconds.\n";
    const BROKEN: &str = "Could not format because the source could not be parsed:\n\nline 2, column 1 of /s/bad.dart: Expected an identifier.\n  ╷\n2 │ \n  │ ^\n  ╵\n";
    const PARSE_SUMMARY: &str = "Formatted 2 files (0 changed) in 0.00 seconds.\n";

    #[test]
    fn dart_format_reports_changed_files() {
        let files = &FILES[..2];
        let findings =
            parse_dart_format(DIRTY.as_bytes(), b"", Some(1_i32), files).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/dirty.dart");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        let actual = parse_dart_format(
            b"Formatted 2 files (0 changed) in 0 seconds.\n",
            b"",
            Some(0_i32),
            files,
        )
        .expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn dart_format_matches_a_lowercase_drive_letter() {
        let files = ["D:/w/dirty.dart"];
        let out = b"Changed d:/w/dirty.dart\nFormatted 1 files (1 changed) in 0.01 seconds.\n";
        let findings = parse_dart_format(out, b"", Some(1_i32), &files).expect("parsed");
        assert_eq!(findings[0].file, "D:/w/dirty.dart");
    }

    #[test]
    fn dart_format_matches_a_forward_slash_syntax_error_to_a_backslash_file() {
        let files = [r"D:\w\bad.dart"];
        let out = b"Formatted 0 files (0 changed) in 0.00 seconds.\n";
        let err = b"line 2, column 1 of d:/w/bad.dart: Expected an identifier.\n";
        let findings = parse_dart_format(out, err, Some(65_i32), &files).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, r"D:\w\bad.dart");
    }

    #[test]
    fn dart_format_fails_closed_when_exit_and_output_disagree() {
        let files = &FILES[..2];
        assert!(
            parse_dart_format(DIRTY.as_bytes(), b"", Some(0_i32), files)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_format(
                b"Formatted 2 files (0 changed) in 0 seconds.\n",
                b"",
                Some(1_i32),
                files
            )
            .err()
            .is_some()
        );
        assert!(
            parse_dart_format(b"", b"", Some(0_i32), files)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_format(b"", b"", Some(1_i32), files)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_format(DIRTY.as_bytes(), b"", Some(2_i32), files)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_format(DIRTY.as_bytes(), b"", None, files)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_format(
                b"Changed /s/other.dart\nFormatted 2 files (1 changed) in 0 seconds.\n",
                b"",
                Some(1_i32),
                files
            )
            .err()
            .is_some()
        );
        assert!(
            parse_dart_format(
                b"Changed /s/dirty.dart\nFormatted 2 files (2 changed) in 0 seconds.\n",
                b"",
                Some(1_i32),
                files
            )
            .err()
            .is_some()
        );
        assert!(
            parse_dart_format(&[0xff], b"", Some(0_i32), files)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_format(CLEAN.as_bytes(), &[0xff], Some(0_i32), files)
                .err()
                .is_some()
        );
    }

    #[test]
    fn dart_format_matches_paths_spelled_from_its_working_directory() {
        let files = ["/work/scratch/matrix/bad.dart"];
        let stderr = "Could not format because the source could not be parsed:\n\nline 2, column 1 of ../work/scratch/matrix/bad.dart: Expected an identifier.\n";
        let findings = parse_dart_format(
            b"Formatted no files in 0.00 seconds.\n",
            stderr.as_bytes(),
            Some(65_i32),
            &files,
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, files[0]);
    }

    #[test]
    fn dart_format_requires_every_file_to_be_accounted_for() {
        assert!(
            parse_dart_format(
                b"Formatted no files in 0.00 seconds.\n",
                b"",
                Some(0_i32),
                &FILES[..2]
            )
            .err()
            .is_some()
        );
        assert!(
            parse_dart_format(
                b"Formatted 1 file (0 changed) in 0.00 seconds.\n",
                b"",
                Some(0_i32),
                &FILES[..2]
            )
            .err()
            .is_some()
        );
        let actual = parse_dart_format(CLEAN.as_bytes(), b"", Some(0_i32), &FILES).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn dart_format_reports_syntax_errors_at_their_location() {
        let files = &FILES[1..];
        let overcounted = parse_dart_format(
            PARSE_SUMMARY.as_bytes(),
            BROKEN.as_bytes(),
            Some(65_i32),
            files,
        );
        assert!(
            overcounted.err().is_some(),
            "an unreached file must not pass"
        );
        let findings = parse_dart_format(
            b"Formatted 1 file (0 changed) in 0.00 seconds.\n",
            BROKEN.as_bytes(),
            Some(65_i32),
            files,
        )
        .expect("parsed");
        assert_eq!(findings.len(), 1);
        let error = &findings[0];
        assert_eq!(error.file, "/s/bad.dart");
        assert_eq!(error.finding.severity, ToolSeverity::Error);
        assert_eq!(error.finding.rule_id, "syntax");
        assert_eq!(error.finding.message, "Expected an identifier.");
        assert_eq!(error.finding.start, TextPosition { line: 2, column: 1 });
    }

    #[test]
    fn dart_format_never_passes_a_parse_failure_without_a_location() {
        let summary = b"Formatted no files in 0.00 seconds.\n";
        let files = ["/s/bad.dart"];
        assert!(
            parse_dart_format(summary, b"", Some(65_i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_format(summary, PARSE_FAILURE.as_bytes(), Some(65_i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_format(summary, BROKEN.as_bytes(), Some(0_i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_dart_format(
                summary,
                b"line 1, column 1 of /s/other.dart: nope\n",
                Some(65_i32),
                &files
            )
            .err()
            .is_some()
        );
    }
}
