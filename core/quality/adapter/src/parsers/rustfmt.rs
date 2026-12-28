use super::common::{
    FileFinding, ParseError, code_name, expect_harmless, finding, known_lexical, missing,
    unformatted_at,
};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const TOOL: &str = "rustfmt";
const HARMLESS: &[&str] = &["warning: rustfmt has failed to format. See previous "];
const IGNORED_SETTING: &[&str] = &[
    "Warning: Unknown configuration option ",
    "Warning: can't set ",
];
pub const UNFORMATTABLE: &str = "unformattable";

struct Notice<'input> {
    place: Option<&'input str>,
    severity: ToolSeverity,
    title: &'input str,
}

struct Location<'input> {
    in_output: bool,
    path: &'input str,
    rule: &'static str,
    start: TextPosition,
}

struct Hunk<'input> {
    file: &'input str,
    lines: Vec<&'input str>,
    row: u64,
}

#[inline]
pub fn parse_rustfmt(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let stdout_text = core::str::from_utf8(stdout).map_err(|err| ParseError::Shape {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    let stderr_text = core::str::from_utf8(stderr).map_err(|err| ParseError::Shape {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    let mut findings = Vec::new();
    let mut hunks: Vec<Hunk<'_>> = Vec::new();
    for line in stdout_text.lines() {
        if let Some(header) = line.strip_prefix("Diff in ") {
            let (path, row) = rustfmt_header(header)?;
            let checked = known_lexical(TOOL, files, path)?;
            findings.push(unformatted_at(
                TOOL,
                checked,
                row,
                1,
                ColumnEncoding::Scalars,
            ));
            hunks.push(Hunk {
                file: checked,
                lines: Vec::new(),
                row,
            });
        } else if let Some(hunk) = hunks.last_mut() {
            hunk.lines.push(line);
        }
    }
    for notice in notices(stderr_text) {
        let Some(place) = notice.place else {
            if notice.severity == ToolSeverity::Error {
                return Err(ParseError::shape(TOOL, notice.title));
            }
            if IGNORED_SETTING
                .iter()
                .any(|start| notice.title.starts_with(start))
            {
                return Err(ParseError::shape(
                    TOOL,
                    format!(
                        "the rustfmt config holds a setting that rustfmt ignores, remove or fix it: {}",
                        notice.title
                    ),
                ));
            }
            if !notice.title.contains("` option is deprecated") {
                expect_harmless(TOOL, notice.title, HARMLESS)?;
            }
            continue;
        };
        let location = rustfmt_location(place)?;
        let checked = known_lexical(TOOL, files, location.path)?;
        findings.push(finding(
            TOOL,
            checked,
            location.rule.to_owned(),
            notice.title.to_owned(),
            notice.severity,
            if location.in_output {
                source_position(&hunks, checked, location.start)
            } else {
                location.start
            },
            ColumnEncoding::Scalars,
        ));
    }
    if findings.is_empty() && code != Some(0i32) {
        return Err(ParseError::Shape {
            detail: format!(
                "exit {} with no Diff headers or error blocks",
                code_name(code)
            ),
            tool: TOOL,
        });
    }
    Ok(findings)
}

fn rustfmt_header(header: &str) -> Result<(&str, u64), ParseError> {
    let (rest, tail) = header
        .rsplit_once(':')
        .ok_or_else(|| missing("rustfmt", "Diff header", header))?;
    if !tail.is_empty() {
        return Err(ParseError::Shape {
            detail: format!("malformed Diff header: {header}"),
            tool: "rustfmt",
        });
    }
    let (path, line_text) = rest
        .rsplit_once(':')
        .ok_or_else(|| missing("rustfmt", "Diff header", header))?;
    let line = line_text
        .parse::<u64>()
        .map_err(|error| ParseError::Shape {
            detail: format!("malformed Diff header: {header}: {error}"),
            tool: "rustfmt",
        })?;
    if path.is_empty() || line == 0 {
        return Err(ParseError::Shape {
            detail: format!("malformed Diff header: {header}"),
            tool: "rustfmt",
        });
    }
    Ok((path, line))
}

fn notices(stderr: &str) -> Vec<Notice<'_>> {
    let mut found: Vec<Notice<'_>> = Vec::new();
    for line in stderr.lines().map(str::trim_start) {
        if let Some(place) = line.strip_prefix("--> ") {
            if let Some(notice) = found.last_mut()
                && notice.place.is_none()
            {
                notice.place = Some(place);
            }
            continue;
        }
        let severity = if line.starts_with("error") || line.starts_with("Error") {
            ToolSeverity::Error
        } else if line.starts_with("warning") || line.starts_with("Warning") {
            ToolSeverity::Warning
        } else {
            continue;
        };
        found.push(Notice {
            place: None,
            severity,
            title: line,
        });
    }
    found
}

fn source_position(hunks: &[Hunk<'_>], file: &str, output: TextPosition) -> TextPosition {
    let mut added = 0u64;
    let mut removed = 0u64;
    let mut source_line = 0u64;
    for hunk in hunks.iter().filter(|hunk| hunk.file == file) {
        let mut output_line = hunk.row.saturating_add(added).saturating_sub(removed);
        if hunk.row < source_line || output.line < output_line {
            break;
        }
        source_line = hunk.row;
        for line in &hunk.lines {
            if line.starts_with('-') {
                source_line = source_line.saturating_add(1);
                removed = removed.saturating_add(1);
                continue;
            }
            let inserted = line.starts_with('+');
            if output_line == output.line {
                return if inserted {
                    TextPosition {
                        line: source_line.saturating_sub(1),
                        column: 1,
                    }
                } else {
                    TextPosition {
                        line: source_line,
                        column: output.column,
                    }
                };
            }
            output_line = output_line.saturating_add(1);
            if inserted {
                added = added.saturating_add(1);
            } else {
                source_line = source_line.saturating_add(1);
            }
        }
    }
    TextPosition {
        line: output.line.saturating_add(removed).saturating_sub(added),
        column: output.column,
    }
}

fn rustfmt_location(place: &str) -> Result<Location<'_>, ParseError> {
    let mut path = place;
    let mut numbers: Vec<u64> = Vec::new();
    while let Some((head, tail)) = path.rsplit_once(':')
        && let Ok(number) = tail.parse::<u64>()
    {
        path = head;
        numbers.push(number);
    }
    let (line, column, rule, in_output) = match *numbers.as_slice() {
        [column, line] => (line, column, "", false),
        [column, line, _] => (line, column, UNFORMATTABLE, true),
        [line] => (line, 1, UNFORMATTABLE, false),
        _ => return Err(missing(TOOL, "error location", place)),
    };
    if path.is_empty() {
        return Err(missing(TOOL, "error location", place));
    }
    Ok(Location {
        in_output,
        path,
        rule,
        start: TextPosition { line, column },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rustfmt_reports_diff_headers_and_syntax_blocks() {
        let dirty = parse_rustfmt(
            b"Diff in /s/dirty.rs:1:\n-fn  main( ){}\n+fn main() {}\n",
            b"",
            Some(1i32),
            &["/s/dirty.rs"],
        )
        .expect("parsed");
        assert_eq!(dirty.len(), 1);
        assert_eq!(dirty[0].finding.message, "file is not formatted");
        assert_eq!(dirty[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(dirty[0].finding.start, TextPosition { line: 1, column: 1 });

        let broken = parse_rustfmt(
            b"",
            b"error: this file contains an unclosed delimiter\n --> /s/broken.rs:1:12\n  |\n",
            Some(1i32),
            &["/s/broken.rs"],
        )
        .expect("parsed");
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].finding.severity, ToolSeverity::Error);
        assert_eq!(
            broken[0].finding.start,
            TextPosition {
                line: 1,
                column: 12
            }
        );
        assert!(broken[0].finding.message.starts_with("error:"));

        let actual = parse_rustfmt(b"", b"", Some(0i32), &["/s/clean.rs"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(
            parse_rustfmt(b"", b"", Some(1i32), &["/s/clean.rs"])
                .err()
                .is_some()
        );
        assert!(
            parse_rustfmt(
                b"Diff in /s/other.rs:1:\n",
                b"",
                Some(1i32),
                &["/s/clean.rs"]
            )
            .err()
            .is_some()
        );
    }

    #[test]
    fn rustfmt_places_every_notice() {
        for (stderr, code, severity, rule, title, start) in [
            (
                "error[internal]: left behind trailing whitespace\n --> /s/x.rs:3:3:11\n  |\n3 |     foo();   \n  |           ^^^\n  |\n\n\nwarning: rustfmt has failed to format. See previous 1 errors.\n\n",
                1i32,
                ToolSeverity::Error,
                UNFORMATTABLE,
                "error[internal]: left behind trailing whitespace",
                TextPosition {
                    line: 3,
                    column: 11,
                },
            ),
            (
                "error[internal]: not formatted because a comment would be lost\n --> /s/x.rs:7\n  |\n7 | fn f(\n  |\n  = note: set `error_on_unformatted = false` to suppress the warning against comments or string literals\n\n\nwarning: rustfmt has failed to format. See previous 1 errors.\n\n",
                0i32,
                ToolSeverity::Error,
                UNFORMATTABLE,
                "error[internal]: not formatted because a comment would be lost",
                TextPosition { line: 7, column: 1 },
            ),
            (
                "error: invalid attribute\n --> /s/x.rs:2\n  |\n2 | #[rustfmt::other]\n  |\n\n\nwarning: rustfmt has failed to format. See previous 1 errors.\n\n",
                1i32,
                ToolSeverity::Error,
                UNFORMATTABLE,
                "error: invalid attribute",
                TextPosition { line: 2, column: 1 },
            ),
            (
                "warning: `rustfmt_skip` is deprecated; use `rustfmt::skip`\n --> /s/x.rs:4\n  |\n4 | #[rustfmt_skip]\n  |\n\n\nwarning: rustfmt has failed to format. See previous 1 errors.\n\n",
                1i32,
                ToolSeverity::Warning,
                UNFORMATTABLE,
                "warning: `rustfmt_skip` is deprecated; use `rustfmt::skip`",
                TextPosition { line: 4, column: 1 },
            ),
            (
                "error: expected one of `!` or `::`, found `x`\n --> /s/x.rs:5:9\n  |\n5 | nonsense x\n  |          ^ expected one of `!` or `::`\n\n",
                1i32,
                ToolSeverity::Error,
                "",
                "error: expected one of `!` or `::`, found `x`",
                TextPosition { line: 5, column: 9 },
            ),
        ] {
            let found =
                parse_rustfmt(b"", stderr.as_bytes(), Some(code), &["/s/x.rs"]).expect(title);
            assert_eq!(found.len(), 1, "{title}: {found:?}");
            assert_eq!(found[0].file, "/s/x.rs", "{title}");
            assert_eq!(found[0].finding.message, title);
            assert_eq!(found[0].finding.rule_id, rule, "{title}");
            assert_eq!(found[0].finding.severity, severity, "{title}");
            assert_eq!(found[0].finding.start, start, "{title}");
        }
    }

    #[test]
    fn rustfmt_places_trailing_whitespace_in_the_checked_text() {
        const DIFF: &str = concat!(
            "Diff in /s/x.rs:1:\n",
            "-fn  a(){b();c();}\n",
            "+fn a() {\n",
            "+    b();\n",
            "+    c();\n",
            "+}\n",
            " fn b() {\n",
            "-  m!(1 2   \n",
            "+    m!(1 2   \n",
            "     3);\n",
            " }\n",
            " fn c() {}\n",
            "Diff in /s/x.rs:14:\n",
            " fn h() {}\n",
            " fn i() {}\n",
            " fn j() {}\n",
            "-fn  k(){}\n",
            "+fn k() {}\n",
            " fn l() {}\n",
            " fn m() {}\n",
            " fn n() {}\n",
            "Diff in /s/x.rs:21:\n",
            " fn o() {}\n",
            " fn p() {}\n",
            " fn q() {}\n",
            "-fn  r(){s();}\n",
            "+fn r() {\n",
            "+    s();\n",
            "+}\n",
            " fn t() {\n",
            "     m!(7 8   \n",
            "     9);\n",
        );
        const OTHER: &str = "Diff in /s/other.rs:1:\n-fn  o(){p();}\n+fn o() {\n+    p();\n+}\n";
        let position = |stdout: &str, line: u64| {
            let stderr = format!(
                "error[internal]: left behind trailing whitespace\n --> /s/x.rs:{line}:{line}:11\n"
            );
            let found = parse_rustfmt(
                stdout.as_bytes(),
                stderr.as_bytes(),
                Some(1i32),
                &["/s/x.rs", "/s/other.rs"],
            )
            .expect("parsed");
            found.last().expect("a notice").finding.start
        };
        for stdout in [
            DIFF.to_owned(),
            DIFF.repeat(2),
            format!("{OTHER}{DIFF}{OTHER}"),
        ] {
            for (reported, line, column) in [
                (5, 2, 11),
                (6, 3, 1),
                (7, 4, 11),
                (14, 11, 11),
                (17, 14, 11),
                (20, 17, 1),
                (31, 26, 11),
                (35, 30, 11),
            ] {
                assert_eq!(
                    position(&stdout, reported),
                    TextPosition { line, column },
                    "output line {reported} of {stdout}"
                );
            }
        }
        for stdout in ["", OTHER] {
            assert_eq!(
                position(stdout, 6),
                TextPosition {
                    line: 6,
                    column: 11
                },
                "{stdout}"
            );
        }
        assert_eq!(
            position("Diff in /s/x.rs:1:\n+use a;\n fn b() {}\n", 1),
            TextPosition { line: 0, column: 1 }
        );
    }

    #[test]
    fn rustfmt_failures_are_not_hidden_by_findings() {
        for line in [
            "Error writing files: failed to resolve mod `child`: /s/child.rs does not exist",
            "Error: file `/s/gone.rs` does not exist",
            "error: could not read the file",
            "warning: something new",
        ] {
            let err = parse_rustfmt(
                b"Diff in /s/x.rs:1:\n-fn  a(){}\n+fn a() {}\n",
                format!("{line}\n").as_bytes(),
                Some(1i32),
                &["/s/x.rs"],
            )
            .expect_err(line);
            assert!(err.to_string().contains(line), "{err}");
        }
    }

    #[test]
    fn rustfmt_fails_on_a_setting_it_ignores() {
        for line in [
            "Warning: can't set `imports_granularity = Crate`, unstable features are only available in nightly channel.",
            "Warning: Unknown configuration option `no_such_option`",
        ] {
            let stderr = format!("{line}\n");
            let err =
                parse_rustfmt(b"", stderr.as_bytes(), Some(0i32), &["/s/x.rs"]).expect_err(line);
            let message = err.to_string();
            assert!(message.contains("rustfmt config"), "{message}");
            assert!(message.contains(line), "{message}");
        }
    }

    #[test]
    fn rustfmt_accepts_a_deprecated_setting_it_still_applies() {
        let found = parse_rustfmt(
            b"",
            b"Warning: the `version` option is deprecated. Use `style_edition` instead.\n",
            Some(0i32),
            &["/s/x.rs"],
        )
        .expect("parsed");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn rustfmt_rejects_bytes_headers_and_locations() {
        assert!(
            parse_rustfmt(b"\xff", b"", Some(1i32), &["/s/x.rs"])
                .err()
                .is_some()
        );
        assert!(
            parse_rustfmt(b"", b"\xff", Some(1i32), &["/s/x.rs"])
                .err()
                .is_some()
        );
        for header in [
            "Diff in nocolon",
            "Diff in /s/x.rs:1:extra",
            "Diff in /s/x.rs:abc:",
            "Diff in :0:",
        ] {
            assert!(
                parse_rustfmt(header.as_bytes(), b"", Some(1i32), &["/s/x.rs"])
                    .err()
                    .is_some(),
                "header: {header}"
            );
        }
        let actual =
            parse_rustfmt(b"", b" --> /s/x.rs:1:1\n", Some(0i32), &["/s/x.rs"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(
            parse_rustfmt(
                b"",
                b"error: boom\n --> /s/x.rs:a:b\n",
                Some(1i32),
                &["/s/x.rs"]
            )
            .err()
            .is_some()
        );
    }

    #[test]
    fn rustfmt_matches_parent_relative_path_modules() {
        let files = ["/s/src/lib.rs", "/s/shared/util.rs"];
        let found = parse_rustfmt(
            b"Diff in /s/src/../shared/util.rs:1:\n",
            b"",
            Some(1i32),
            &files,
        )
        .expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/s/shared/util.rs");
        let located = parse_rustfmt(
            b"",
            b"error: x\n --> /s/src/./../shared/util.rs:2:3\n",
            Some(1i32),
            &files,
        )
        .expect("parsed");
        assert_eq!(located[0].file, "/s/shared/util.rs");
        assert_eq!(located[0].finding.severity, ToolSeverity::Error);
        let err = parse_rustfmt(b"Diff in /s/src/../other.rs:1:\n", b"", Some(1i32), &files)
            .expect_err("unknown");
        assert!(
            matches!(err, ParseError::UnknownFile { ref path, .. } if path == "/s/src/../other.rs")
        );
        assert!(
            parse_rustfmt(
                b"Diff in /s/../../shared/util.rs:1:\n",
                b"",
                Some(1i32),
                &files
            )
            .err()
            .is_some()
        );
    }
}
