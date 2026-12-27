use super::common::{
    FileFinding, ParseError, as_text, code_name, finding, known_native, known_native_for, row_col,
    unformatted_file, unplaced, uri_path,
};
use dx_host::Os;

use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const TOOL: &str = "pkl";
const TRAILER: &str = "An error occurred during formatting.";

const NOT_CHECKED: &str = "not-checked";
const REFUSED: [&str; 2] = ["Refusing to load module `", "Refusing to read resource `"];
const NOT_ALLOWED: &str = "because it does not match any entry in the ";
const NO_PROJECT: &str = "Cannot resolve dependency because there is no project found.";

const UNSET: &str = "but its value is undefined.";

const EVAL_HEADER: &str = "\u{2013}\u{2013} Pkl Error \u{2013}\u{2013}";

#[inline]
pub fn parse_pkl(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    parse_pkl_for(stdout, stderr, code, files, Os::host())
}

fn parse_pkl_for(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
    os: Os,
) -> Result<Vec<FileFinding>, ParseError> {
    let listed = as_text(TOOL, stdout)?;
    let errors = as_text(TOOL, stderr)?;
    let mut findings = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for line in listed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let file = known_native_for(TOOL, files, line, os)?;
        if seen.contains(&file) {
            continue;
        }
        seen.push(file);
        findings.push(unformatted_file(TOOL, file));
    }
    match code {
        Some(0) if findings.is_empty() && errors.trim().is_empty() => Ok(findings),
        Some(11) if !findings.is_empty() && errors.trim().is_empty() => Ok(findings),
        Some(1) => {
            let before = findings.len();
            findings.extend(format_errors(errors, files, os)?);
            if findings.len() == before {
                return Err(ParseError::shape(TOOL, "exit 1 with no located errors"));
            }
            Ok(findings)
        }
        _ => Err(ParseError::shape(
            TOOL,
            format!("unexpected exit {} with output", code_name(code)),
        )),
    }
}

fn format_errors(stderr: &str, files: &[&str], os: Os) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings = Vec::new();
    let mut closed = false;
    for line in stderr
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
    {
        if closed {
            return Err(ParseError::shape(
                TOOL,
                format!("output after the closing line: {line}"),
            ));
        }
        if line == TRAILER {
            closed = true;
            continue;
        }
        let Some((path, message)) = line
            .strip_prefix("Could not format `")
            .and_then(|rest| rest.split_once("`: "))
        else {
            return Err(ParseError::shape(
                TOOL,
                format!("unrecognized error output: {line}"),
            ));
        };
        let file = known_native_for(TOOL, files, path, os)?;
        let (text, start) = split_location(message);
        findings.push(finding(
            TOOL,
            file,
            String::new(),
            text.to_owned(),
            ToolSeverity::Error,
            start,
            ColumnEncoding::Utf16,
        ));
    }
    if !closed {
        return Err(ParseError::shape(
            TOOL,
            "error output without the closing line",
        ));
    }
    Ok(findings)
}

fn split_location(message: &str) -> (&str, TextPosition) {
    let located = message.strip_suffix(')').and_then(|rest| {
        let (text, range) = rest.rsplit_once(" at (")?;
        let start = range.split_once(" - ").map_or(range, |(start, _)| start);
        let (line, column) = row_col(start, ':')?;
        Some((text.trim_end_matches('.'), TextPosition { column, line }))
    });
    located.unwrap_or((message, TextPosition::FILE))
}

#[inline]
pub fn parse_pkl_eval(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    module: &str,
    known: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let _: &str = as_text(TOOL, stdout)?;
    let errors = as_text(TOOL, stderr)?;
    match code {
        Some(0) if errors.trim().is_empty() => Ok(Vec::new()),
        Some(1) => eval_error(errors, module, known).map(|found| vec![found]),
        _ => Err(ParseError::shape(
            TOOL,
            format!("unexpected eval exit {} with output", code_name(code)),
        )),
    }
}

fn eval_error(stderr: &str, module: &str, known: &[&str]) -> Result<FileFinding, ParseError> {
    let lines: Vec<&str> = stderr.lines().map(str::trim_end).collect();
    let Some((header, body)) = lines.split_first() else {
        return Err(ParseError::shape(
            TOOL,
            "eval error output is not a single Pkl Error block",
        ));
    };
    if *header != EVAL_HEADER || body.contains(&EVAL_HEADER) {
        return Err(ParseError::shape(
            TOOL,
            "eval error output is not a single Pkl Error block",
        ));
    }
    let message = body
        .iter()
        .take_while(|line| !line.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
    if message.is_empty() {
        return Err(ParseError::shape(TOOL, "Pkl Error block without a message"));
    }
    let caused_by_module = is_remote(&message) || message.contains(UNSET);
    let (rule, message) = if is_remote(&message) {
        (
            NOT_CHECKED,
            format!(
                "not checked, because dx evaluates Pkl without the network and without a project: {message}"
            ),
        )
    } else {
        ("", message)
    };
    let located = lines.iter().enumerate().find_map(|(at, line)| {
        let (path, row) = frame_location(line)?;
        if caused_by_module && known_native(TOOL, &[module], &path).is_err() {
            return None;
        }
        Some((path, row, frame_column(lines.get(..at)?)))
    });
    let Some((path, row, column)) = located else {
        return unplaced(
            TOOL,
            &[module],
            rule.to_owned(),
            message,
            ToolSeverity::Error,
        );
    };
    let file = known_native(TOOL, known, &path)?;
    Ok(finding(
        TOOL,
        file,
        rule.to_owned(),
        message,
        ToolSeverity::Error,
        TextPosition { column, line: row },
        ColumnEncoding::Utf16,
    ))
}

fn is_remote(message: &str) -> bool {
    message.starts_with(NO_PROJECT)
        || message.contains(NOT_ALLOWED)
            && REFUSED.iter().any(|refused| message.starts_with(refused))
}

fn frame_location(frame: &str) -> Option<(String, u64)> {
    let inner = frame
        .strip_prefix("at ")?
        .strip_suffix(')')?
        .rsplit_once(" (")?
        .1;
    let (uri, row) = inner.rsplit_once(", line ")?;
    let path = uri_path(uri.strip_prefix("file://")?);
    if !dx_path_core::is_absolute(&path) {
        return None;
    }
    Some((path, row.parse().ok()?))
}

fn frame_column(before: &[&str]) -> u64 {
    let &[.., snippet, carets] = before else {
        return 1;
    };
    let Some(gutter) = snippet.find("| ").map(|at| at + 2) else {
        return 1;
    };
    let Some((lead, _)) = carets.split_once('^') else {
        return 1;
    };
    let offset = lead.chars().count().saturating_sub(gutter);
    offset as u64 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 4] = ["/s/main.pkl", "/s/lib/a.pkl", "/s/bad.pkl", "/s/open.pkl"];
    const BROKEN: &str = "Could not format `/s/bad.pkl`: Unexpected token `=`. at (1:5 - 1:6)\nCould not format `/s/open.pkl`: org.pkl.parser.ParserError: Missing `\"` delimiter.\nAn error occurred during formatting.\n";

    const OWNED: &str = "/s/main.pkl";
    const KNOWN: [&str; 2] = ["/s/main.pkl", "/s/lib/dep.pkl"];
    const FRAMES: &str = "\n131 | renderer.renderDocument(value)\n      ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^\nat pkl.base#Module.output.text (https://github.com/apple/pkl/blob/0.32.1/stdlib/base.pkl#L131)\n";

    #[test]
    fn pkl_lists_unformatted_files() {
        let findings =
            parse_pkl(b"/s/main.pkl\n/s/lib/a.pkl\n", b"", Some(11i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "/s/main.pkl");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        let actual = parse_pkl(b"", b"", Some(0i32), &FILES).expect("ok");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn pkl_locates_errors_next_to_unformatted_files() {
        let findings =
            parse_pkl(b"/s/lib/a.pkl\n", BROKEN.as_bytes(), Some(1i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 3);
        assert_eq!(findings[1].file, "/s/bad.pkl");
        assert_eq!(findings[1].finding.message, "Unexpected token `=`");
        assert_eq!(findings[1].finding.severity, ToolSeverity::Error);
        assert_eq!(findings[1].finding.start.line, 1);
        assert_eq!(findings[1].finding.start.column, 5);
        assert_eq!(findings[2].file, "/s/open.pkl");
        assert_eq!(findings[2].finding.start, TextPosition::FILE);
    }

    #[test]
    fn pkl_locates_errors_with_a_single_position() {
        let stderr = "Could not format `/s/bad.pkl`: Unexpected end of file. at (4:29)\nAn error occurred during formatting.\n";
        let findings = parse_pkl(b"", stderr.as_bytes(), Some(1i32), &FILES).expect("ok");
        assert_eq!(findings[0].finding.message, "Unexpected end of file");
        assert_eq!(findings[0].finding.start.line, 4);
        assert_eq!(findings[0].finding.start.column, 29);
        assert_eq!(findings[0].finding.encoding, ColumnEncoding::Utf16);
    }

    #[test]
    fn pkl_never_reports_a_failure_as_clean() {
        assert!(parse_pkl(b"", b"", Some(11i32), &FILES).err().is_some());
        assert!(parse_pkl(b"", b"", Some(1i32), &FILES).err().is_some());
        assert!(parse_pkl(b"", b"", Some(2i32), &FILES).err().is_some());
        assert!(parse_pkl(b"", b"", None, &FILES).err().is_some());
        assert!(
            parse_pkl(b"/s/main.pkl\n", b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_pkl(b"", b"warning\n", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(parse_pkl(&[0xff], b"", Some(0i32), &FILES).err().is_some());
        let crash = b"An unexpected error has occurred. Would you mind filing a bug report?\n\njava.lang.IndexOutOfBoundsException\n";
        assert!(parse_pkl(b"", crash, Some(1i32), &FILES).err().is_some());
        let io = b"IO error while reading `/s/gone.pkl`: /s/gone.pkl\nAn error occurred during formatting.\n";
        assert!(parse_pkl(b"", io, Some(1i32), &FILES).err().is_some());
        assert!(
            parse_pkl(
                b"",
                b"Could not format `/s/bad.pkl`: x\n",
                Some(1i32),
                &FILES
            )
            .err()
            .is_some()
        );
    }

    #[test]
    fn pkl_cannot_report_a_file_outside_the_run() {
        let err = parse_pkl(b"/elsewhere.pkl\n", b"", Some(11i32), &FILES).expect_err("fails");
        assert!(matches!(err, ParseError::UnknownFile { .. }));
        let stderr = b"Could not format `/elsewhere.pkl`: x at (1:1 - 1:2)\nAn error occurred during formatting.\n";
        let located = parse_pkl(b"", stderr, Some(1i32), &FILES).expect_err("fails");
        assert!(matches!(located, ParseError::UnknownFile { .. }));
    }

    #[test]
    fn pkl_backslash_paths_resolve_only_on_windows() {
        let files = ["m/a.pkl"];
        let stderr = b"Could not format `m\\a.pkl`: x at (2:3 - 2:4)\nAn error occurred during formatting.\n";
        for os in [Os::Windows, Os::Linux, Os::Macos] {
            let listed = parse_pkl_for(b"m\\a.pkl\nm/a.pkl\n", b"", Some(11i32), &files, os);
            let located = parse_pkl_for(b"", stderr, Some(1i32), &files, os);
            if os == Os::Windows {
                assert_eq!(listed.expect("ok").len(), 1);
                assert_eq!(located.expect("ok")[0].file, "m/a.pkl");
            } else {
                assert!(matches!(listed, Err(ParseError::UnknownFile { .. })));
                assert!(matches!(located, Err(ParseError::UnknownFile { .. })));
            }
        }
    }

    fn block(message: &str, snippet: &str, carets: &str, file: &str) -> String {
        format!(
            "\u{2013}\u{2013} Pkl Error \u{2013}\u{2013}\n{message}\n\n{snippet}\n{carets}\nat main#x (file://{file}, line 1)\n{FRAMES}"
        )
    }

    #[test]
    fn eval_clean_is_exit_zero_with_quiet_stderr() {
        let actual = parse_pkl_eval(b"x = 1\n", b"", Some(0i32), OWNED, &KNOWN).expect("ok");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn eval_reports_a_type_mismatch_with_its_location() {
        let err = block(
            "Expected value of type `Int`, but got type `String`.\nValue: \"a\"",
            "1 | x: Int = \"a\"",
            "       ^^^",
            OWNED,
        );
        let found = parse_pkl_eval(b"", err.as_bytes(), Some(1i32), OWNED, &KNOWN).expect("ok");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, OWNED);
        assert_eq!(found[0].finding.start.line, 1);
        assert_eq!(found[0].finding.start.column, 4);
        assert_eq!(found[0].finding.encoding, ColumnEncoding::Utf16);
        assert!(
            found[0]
                .finding
                .message
                .starts_with("Expected value of type")
        );
    }

    #[test]
    fn eval_reports_an_undefined_property() {
        let err = block("Cannot find property `y`.", "1 | x = y", "        ^", OWNED);
        let found = parse_pkl_eval(b"", err.as_bytes(), Some(1i32), OWNED, &KNOWN).expect("ok");
        assert_eq!(found[0].finding.message, "Cannot find property `y`.");
        assert_eq!(found[0].finding.start.column, 9 - 4);
    }

    #[test]
    fn eval_names_what_it_could_not_check_offline() {
        let refused = [
            "Refusing to load module `package://example.com/a@1.0.0#/A.pkl` because it does not match any entry in the module allowlist (`--allowed-modules`).",
            "Refusing to read resource `https://example.com/a.json` because it does not match any entry in the resource allowlist (`--allowed-resources`).",
            "Cannot resolve dependency because there is no project found.",
        ];
        for message in refused {
            let err = block(message, "1 | import \"a\"", "    ^^^^^^^^^^", OWNED);
            let found = parse_pkl_eval(b"", err.as_bytes(), Some(1i32), OWNED, &KNOWN).expect("ok");
            assert_eq!(found[0].finding.rule_id, "not-checked");
            assert_eq!(found[0].file, OWNED);
            assert!(found[0].finding.message.contains(message), "{message}");
        }
        let outside = "Refusing to load module `file:///other/a.pkl` because it is not within the root directory (`--root-dir`).";
        let err = block(outside, "1 | import \"a\"", "    ^^^^^^^^^^", OWNED);
        let found = parse_pkl_eval(b"", err.as_bytes(), Some(1i32), OWNED, &KNOWN).expect("ok");
        assert_eq!(found[0].finding.rule_id, "");
    }

    #[test]
    fn eval_shows_an_unset_value_and_a_remote_module_on_the_evaluated_module() {
        for message in [
            "Tried to read property `name` but its value is undefined.",
            "Cannot resolve dependency because there is no project found.",
        ] {
            let err = block(message, "1 | name: String", "    ^^^^", "/s/lib/dep.pkl");
            let found = parse_pkl_eval(b"", err.as_bytes(), Some(1i32), OWNED, &KNOWN).expect("ok");
            assert_eq!(found[0].file, OWNED);
            assert!(found[0].finding.message.ends_with(message));
        }
    }

    #[test]
    fn eval_returns_an_error_located_in_an_imported_file_with_its_path() {
        let err = block(
            "Cannot find property `y`.",
            "1 | v = y",
            "        ^",
            "/s/lib/dep.pkl",
        );
        let found = parse_pkl_eval(b"", err.as_bytes(), Some(1i32), OWNED, &KNOWN).expect("ok");
        assert_eq!(found[0].file, "/s/lib/dep.pkl");
    }

    #[test]
    fn eval_decodes_percent_escapes_in_paths() {
        let known = ["/s/a b.pkl"];
        let err = block("Oops.", "1 | x", "    ^", "/s/a%20b.pkl");
        let found = parse_pkl_eval(b"", err.as_bytes(), Some(1i32), known[0], &known).expect("ok");
        assert_eq!(found[0].file, "/s/a b.pkl");
    }

    #[test]
    fn eval_never_reports_an_unexpected_shape_as_clean() {
        assert!(
            parse_pkl_eval(b"", b"", Some(1i32), OWNED, &KNOWN)
                .err()
                .is_some()
        );
        assert!(
            parse_pkl_eval(b"", b"warning\n", Some(0i32), OWNED, &KNOWN)
                .err()
                .is_some()
        );
        assert!(
            parse_pkl_eval(b"", b"", Some(2i32), OWNED, &KNOWN)
                .err()
                .is_some()
        );
        assert!(
            parse_pkl_eval(b"", b"", None, OWNED, &KNOWN)
                .err()
                .is_some()
        );
        assert!(
            parse_pkl_eval(&[0xff], b"", Some(0i32), OWNED, &KNOWN)
                .err()
                .is_some()
        );
        let ok = block("Oops.", "1 | x", "    ^", OWNED);
        let twice = format!("{ok}{ok}");
        assert!(
            parse_pkl_eval(b"", twice.as_bytes(), Some(1i32), OWNED, &KNOWN)
                .err()
                .is_some()
        );
        let junk = format!("crash\n{ok}");
        assert!(
            parse_pkl_eval(b"", junk.as_bytes(), Some(1i32), OWNED, &KNOWN)
                .err()
                .is_some()
        );
    }

    #[test]
    fn eval_shows_an_error_without_a_file_frame_on_the_evaluated_module() {
        let module = KNOWN[1];
        for frames in ["", FRAMES] {
            let stderr = format!("{EVAL_HEADER}\nRefusing to load module.\n{frames}");
            let found =
                parse_pkl_eval(b"", stderr.as_bytes(), Some(1i32), module, &KNOWN).expect("ok");
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].file, module);
            assert_eq!(found[0].finding.message, "Refusing to load module.");
        }
    }

    #[test]
    fn eval_cannot_report_a_file_outside_the_run() {
        let err = block("Oops.", "1 | x", "    ^", "/elsewhere.pkl");
        let got =
            parse_pkl_eval(b"", err.as_bytes(), Some(1i32), OWNED, &KNOWN).expect_err("fails");
        assert!(matches!(got, ParseError::UnknownFile { .. }));
    }
}
