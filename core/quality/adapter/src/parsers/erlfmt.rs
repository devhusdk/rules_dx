use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

use super::common::{
    FileFinding, ParseError, as_text, code_name, extend_last, finding, known, prefixed,
    unformatted_at,
};

const TOOL: &str = "erlfmt";

const NOISE: &[&str] = &[
    "Checking formatting...",
    "All matched files use erlfmt code style!",
    "[warn] Code style issues found in the above file(s). Forgot to run erlfmt?",
];

#[inline]
pub fn parse_erlfmt(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if !as_text(TOOL, stdout)?.trim().is_empty() {
        return Err(ParseError::shape(TOOL, "--check wrote to stdout"));
    }
    let text = as_text(TOOL, stderr)?;
    let mut unformatted: Vec<FileFinding> = Vec::new();
    let mut errors = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || NOISE.contains(&line) {
            continue;
        }
        if let Some(path) = line.strip_prefix("[warn] ") {
            let checked = known(TOOL, files, path)?;
            if !unformatted.iter().any(|found| found.file == checked) {
                unformatted.push(unformatted_at(TOOL, checked, 1, 1, ColumnEncoding::Scalars));
            }
            continue;
        }
        if let Some(error) = located_error(line, files) {
            errors.push(error);
        } else {
            extend_last(TOOL, &mut errors, line)?;
        }
    }
    let shaped = match code {
        Some(0i32) => unformatted.is_empty(),
        Some(1i32) => !unformatted.is_empty(),
        Some(4i32) => !errors.is_empty(),
        _ => false,
    };
    if !shaped {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {} with {} unformatted files and {} errors",
                code_name(code),
                unformatted.len(),
                errors.len()
            ),
        ));
    }
    unformatted.extend(errors);
    Ok(unformatted)
}

fn located_error(line: &str, files: &[&str]) -> Option<FileFinding> {
    let (file, rest) = prefixed(line, files)?;
    let mut parts = rest.splitn(3, ':');
    let first = parts.next().and_then(|part| part.parse::<u64>().ok());
    let second = parts.next();
    let (row, col, message, rule) = match (first, second.and_then(|part| part.parse().ok())) {
        (Some(row), Some(col)) => (row, col, parts.next().unwrap_or(""), "syntax"),
        (Some(row), None) => (
            row,
            1,
            rest.split_once(':').map_or("", |(_, tail)| tail),
            "syntax",
        ),
        (None, _) => (1, 1, rest, "file"),
    };
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(finding(
        TOOL,
        file,
        rule.to_owned(),
        trimmed.to_owned(),
        ToolSeverity::Error,
        TextPosition {
            line: row,
            column: col,
        },
        ColumnEncoding::Scalars,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = "Checking formatting...\n[warn] src/dirty.erl\n[warn] Code style issues found in the above file(s). Forgot to run erlfmt?\n";
    const CLEAN: &str = "Checking formatting...\nAll matched files use erlfmt code style!\n";
    const SKIPPED_FORM: &str = "Checking formatting...\nsrc/bad.erl:2:12: syntax error before: '.'\nAll matched files use erlfmt code style!\n";
    const FATAL: &str =
        "Checking formatting...\nsrc/bad.erl:2:10: unterminated string starting with \"x\\n\"\n";

    #[test]
    fn erlfmt_reports_listed_files() {
        let files = ["src/dirty.erl", "src/clean.erl"];
        let findings = parse_erlfmt(b"", DIRTY.as_bytes(), Some(1i32), &files).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "src/dirty.erl");
        assert_eq!(findings[0].finding.message, "file is not formatted");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
        let actual = parse_erlfmt(b"", CLEAN.as_bytes(), Some(0i32), &files).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(
            parse_erlfmt(b"", CLEAN.as_bytes(), Some(1i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_erlfmt(b"", DIRTY.as_bytes(), Some(0i32), &files)
                .err()
                .is_some()
        );
        assert!(matches!(
            parse_erlfmt(b"", b"[warn] other.erl\n", Some(1i32), &files),
            Err(ParseError::UnknownFile { path, .. }) if path == "other.erl"
        ));
        assert!(
            parse_erlfmt(b"-module(x).\n", CLEAN.as_bytes(), Some(0i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_erlfmt(b"", &[0xff], Some(0i32), &files)
                .err()
                .is_some()
        );
    }

    #[test]
    fn erlfmt_reports_a_skipped_form_even_when_the_exit_is_clean() {
        let files = ["src/bad.erl"];
        let findings =
            parse_erlfmt(b"", SKIPPED_FORM.as_bytes(), Some(0i32), &files).expect("parsed");
        assert_eq!(findings.len(), 1);
        let error = &findings[0].finding;
        assert_eq!(findings[0].file, "src/bad.erl");
        assert_eq!(error.severity, ToolSeverity::Error);
        assert_eq!(error.rule_id, "syntax");
        assert_eq!(error.message, "syntax error before: '.'");
        assert_eq!(
            error.start,
            TextPosition {
                line: 2,
                column: 12
            }
        );
    }

    #[test]
    fn erlfmt_keeps_every_line_of_an_error() {
        let files = ["src/bad.erl"];
        for (stderr, want) in [
            (
                "Checking formatting...\nsrc/bad.erl:3:1: formatter result not equivalent. Please report this bug.\n\nf() ->\n    ok.\n",
                Some("formatter result not equivalent. Please report this bug. f() -> ok."),
            ),
            (
                "Checking formatting...\nsrc/bad.erl:7: formatter result invalid, could not reparse\n",
                Some("formatter result invalid, could not reparse"),
            ),
            (
                "Checking formatting...\nSkipping src/bad.erl because of missing @format pragma\nsrc/bad.erl:7: x\n",
                None,
            ),
        ] {
            let found = parse_erlfmt(b"", stderr.as_bytes(), Some(4i32), &files);
            let message = found.ok().map(|all| all[0].finding.message.clone());
            assert_eq!(message.as_deref(), want, "{stderr}");
        }
    }

    #[test]
    fn erlfmt_reports_fatal_errors_and_rejects_unpinned_exits() {
        let files = ["src/bad.erl", "src/dirty.erl"];
        let findings = parse_erlfmt(b"", FATAL.as_bytes(), Some(4i32), &files).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].finding.message,
            "unterminated string starting with \"x\\n\""
        );
        let read = "src/dirty.erl: no such file or directory\n";
        let read_findings = parse_erlfmt(b"", read.as_bytes(), Some(4i32), &files).expect("parsed");
        assert_eq!(read_findings[0].finding.rule_id, "file");
        assert_eq!(
            read_findings[0].finding.start,
            TextPosition { line: 1, column: 1 }
        );
        let lined = "src/bad.erl:7: bad attribute\n";
        let lined_findings =
            parse_erlfmt(b"", lined.as_bytes(), Some(4i32), &files).expect("parsed");
        assert_eq!(lined_findings[0].finding.start.line, 7);
        assert_eq!(lined_findings[0].finding.message, "bad attribute");
        assert!(
            parse_erlfmt(b"", b"Checking formatting...\n", Some(4i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_erlfmt(b"", FATAL.as_bytes(), Some(2i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_erlfmt(b"", b"erlfmt Internal Error\n", Some(127i32), &files)
                .err()
                .is_some()
        );
        assert!(
            parse_erlfmt(b"", FATAL.as_bytes(), None, &files)
                .err()
                .is_some()
        );
        assert!(
            parse_erlfmt(b"", FATAL.as_bytes(), Some(4i32), &["src/other.erl"])
                .err()
                .is_some()
        );
    }
}
