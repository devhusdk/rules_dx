use quality_finding::common::{
    FileFinding, ParseError, as_text, code_name, digits, finding, known_native, unformatted_file,
};
use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "docstrfmt";
const BLOCK_ERROR: &str = "SyntaxError: ";

#[derive(Default)]
enum Open {
    #[default]
    Nothing,
    Markup,
    Snippet,
}

#[derive(Default)]
struct Report<'input> {
    dirty: Vec<&'input str>,
    done: bool,
    errors: Vec<FileFinding>,
    failed: bool,
    open: Open,
    pending: Vec<String>,
    reported: Option<usize>,
    total: Option<usize>,
}

impl<'input> Report<'input> {
    fn error(&mut self, file: &str, rule: &str, line: u64, message: String) {
        self.errors.push(finding(
            TOOL,
            file,
            rule.to_owned(),
            message,
            ToolSeverity::Error,
            TextPosition { column: 0, line },
            ColumnEncoding::Scalars,
        ));
    }

    fn summary(&mut self, line: &str) -> bool {
        if line == "Done! \u{1f389}" {
            self.done = true;
            return true;
        }
        if line.starts_with("Done, but ") && line.contains(" occurred") {
            self.done = true;
            self.failed = true;
            return true;
        }
        if let Some(summary) = line.strip_suffix(" could be reformatted.")
            && let Some((count_text, all_text)) = summary.split_once(" out of ")
            && let (Some(count), Some(all)) = (leading_number(count_text), leading_number(all_text))
        {
            self.reported = Some(count);
            self.total = Some(all);
            return true;
        }
        if line.ends_with(" checked.")
            && let Some(all) = leading_number(line)
        {
            self.total = Some(all);
            return true;
        }
        false
    }

    fn file_line(&mut self, files: &[&'input str], line: &str) -> Result<bool, ParseError> {
        if let Some(path) = line
            .strip_prefix("File '")
            .and_then(|rest| rest.strip_suffix("' could be reformatted."))
        {
            let file = known_native(TOOL, files, path)?;
            if !self.dirty.contains(&file) {
                self.dirty.push(file);
            }
            self.open = Open::Nothing;
            return Ok(true);
        }
        if let Some(path) = line
            .strip_prefix("Failed to format '")
            .and_then(|rest| rest.strip_suffix('\''))
        {
            let file = known_native(TOOL, files, path)?;
            let reason = std::mem::take(&mut self.pending)
                .join(" ")
                .replace(&format!(" in {path}:"), ":");
            if !reason.is_empty() || !self.errors.iter().any(|error| error.file == file) {
                self.error(
                    file,
                    "failed",
                    0,
                    format!("docstrfmt cannot format this file: {reason}"),
                );
            }
            self.open = Open::Nothing;
            return Ok(true);
        }
        let Some((level, path, number)) = located(line) else {
            return Ok(false);
        };
        let file = known_native(TOOL, files, path)?;
        if !level.is_empty() {
            self.error(file, "markup", number.unwrap_or(0), String::new());
            self.open = Open::Markup;
            return Ok(true);
        }
        let Some(cause) = self.pending.pop_if(|last| last.starts_with(BLOCK_ERROR)) else {
            return Ok(false);
        };
        let reason = cause
            .trim_start_matches(BLOCK_ERROR)
            .trim_end_matches(':')
            .to_owned();
        self.error(
            file,
            "code-block",
            0,
            format!("a Python code block does not parse: {reason}"),
        );
        self.open = Open::Snippet;
        Ok(true)
    }

    fn detail(&mut self, line: &str) {
        match (&self.open, self.errors.last_mut()) {
            (Open::Snippet, _) if line.trim() == "^" => self.open = Open::Nothing,
            (Open::Snippet, Some(error)) if !line.starts_with(BLOCK_ERROR) => {
                error.finding.message.push_str(": ");
                error.finding.message.push_str(line.trim());
            }
            (Open::Markup, Some(error)) => {
                let message = &mut error.finding.message;
                if !message.is_empty() {
                    message.push(' ');
                }
                message.push_str(line.trim());
            }
            _ => {
                self.open = Open::Nothing;
                self.pending.push(line.to_owned());
            }
        }
    }
}

fn located(line: &str) -> Option<(&str, &str, Option<u64>)> {
    let (before, rest) = line.split_once("File \"")?;
    let level = match before {
        "" => "",
        _ => before
            .strip_suffix(": ")
            .filter(|level| matches!(*level, "WARNING" | "ERROR" | "SEVERE"))?,
    };
    let (path, place) = rest.strip_suffix(':')?.rsplit_once('"')?;
    if place.is_empty() {
        return Some((level, path, None));
    }
    let number = place.strip_prefix(", line ")?;
    let unsigned = number.strip_prefix('-').unwrap_or(number);
    let _checked = digits(unsigned)?;
    Some((level, path, digits(number)))
}

#[inline]
pub fn parse_docstrfmt(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let out = as_text(TOOL, stdout)?;
    let err = as_text(TOOL, stderr)?;

    let mut report = Report::default();
    for raw in out.lines().chain(err.lines()) {
        let line = raw.trim_end();
        if line.trim().is_empty() || report.summary(line) || report.file_line(files, line)? {
            continue;
        }
        report.detail(line);
    }
    if let Some(line) = report.pending.first() {
        return Err(ParseError::shape(
            TOOL,
            format!("unrecognized output line: {line}"),
        ));
    }

    if !report.done || report.total != Some(files.len()) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "closing count {:?} does not match {} files, or the run did not finish",
                report.total,
                files.len()
            ),
        ));
    }
    if report
        .reported
        .is_some_and(|count| count != report.dirty.len())
        || report.failed == report.errors.is_empty()
    {
        return Err(ParseError::shape(
            TOOL,
            "summary does not match the files named".to_owned(),
        ));
    }
    let clean = report.dirty.is_empty() && report.errors.is_empty();
    if code != Some(i32::from(!clean)) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "unexpected exit {} with {} unformatted files and {} errors",
                code_name(code),
                report.dirty.len(),
                report.errors.len()
            ),
        ));
    }
    Ok(report
        .dirty
        .into_iter()
        .map(|file| unformatted_file(TOOL, file))
        .chain(report.errors)
        .collect())
}

fn leading_number(text: &str) -> Option<usize> {
    text.split_whitespace().next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 3] = ["/w/a.rst", "/w/b.rst", "/w/sp ace/c.rst"];
    const CLEAN: &str = "3 files was checked.\nDone! \u{1f389}\n";
    const DIRTY: &str = "File '/w/a.rst' could be reformatted.\nFile '/w/sp ace/c.rst' could be reformatted.\n2 out of 3 files could be reformatted.\nDone! \u{1f389}\n";

    #[test]
    fn clean_run_has_no_findings() {
        let actual = parse_docstrfmt(b"", CLEAN.as_bytes(), Some(0i32), &FILES).expect("ok");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn names_each_unformatted_file() {
        let findings = parse_docstrfmt(b"", DIRTY.as_bytes(), Some(1i32), &FILES).expect("ok");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "/w/a.rst");
        assert_eq!(findings[1].file, "/w/sp ace/c.rst");
    }

    #[test]
    fn a_broken_code_block_or_file_is_a_finding() {
        let closing = "1 out of 3 files could be reformatted.\nDone, but 4 errors occurred \u{274c}\u{1f4a5}\u{274c}\n";
        let blocks = [
            "SyntaxError: invalid syntax:\n\nFile \"/w/a.rst\", line 38:\n127.0.0.1 hello.localhost\n\n     ^\nFile '/w/a.rst' could be reformatted.\n",
            "SyntaxError: expected ':':\n\nFile \"/w/a.rst\", line -2:\n    def get(self)\n\n                 ^\n",
            "ValueError: Code not found in /w/b.rst:\nx = = 1\nFailed to format '/w/b.rst'\n",
            "ERROR: File \"/w/sp ace/c.rst\", line 4:\nUnexpected indentation.\nFailed to format '/w/sp ace/c.rst'\n",
        ];
        let text = format!("{}{closing}", blocks.concat());
        let findings = parse_docstrfmt(b"", text.as_bytes(), Some(1i32), &FILES).expect("findings");
        let shown: Vec<(&str, u64, &str)> = findings
            .iter()
            .map(|found| {
                (
                    found.file.as_str(),
                    found.finding.start.line,
                    found.finding.message.as_str(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("/w/a.rst", 0, "file is not formatted"),
                (
                    "/w/a.rst",
                    0,
                    "a Python code block does not parse: invalid syntax: 127.0.0.1 hello.localhost"
                ),
                (
                    "/w/a.rst",
                    0,
                    "a Python code block does not parse: expected ':': def get(self)"
                ),
                (
                    "/w/b.rst",
                    0,
                    "docstrfmt cannot format this file: ValueError: Code not found: x = = 1"
                ),
                ("/w/sp ace/c.rst", 4, "Unexpected indentation."),
            ]
        );
        let unnamed = "Too many open files\n3 files was checked.\nDone, but 1 error occurred\n";
        for (output, code) in [(text.as_str(), 0i32), (unnamed, 1i32)] {
            assert!(
                parse_docstrfmt(b"", output.as_bytes(), Some(code), &FILES)
                    .err()
                    .is_some(),
                "{output}"
            );
        }
    }

    #[test]
    fn anything_else_is_an_error() {
        assert!(
            parse_docstrfmt(b"", b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_docstrfmt(b"", b"", Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_docstrfmt(b"", CLEAN.as_bytes(), Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_docstrfmt(b"", CLEAN.as_bytes(), None, &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_docstrfmt(b"", DIRTY.as_bytes(), Some(0i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_docstrfmt(CLEAN.as_bytes(), b"", Some(0i32), &FILES[..2])
                .err()
                .is_some()
        );
        let none = "0 files was checked.\nDone! \u{1f389}\n";
        assert!(
            parse_docstrfmt(b"", none.as_bytes(), Some(0i32), &FILES)
                .err()
                .is_some()
        );
        let unknown = "File '/w/other.rst' could be reformatted.\n1 out of 3 files could be reformatted.\nDone! \u{1f389}\n";
        assert!(
            parse_docstrfmt(b"", unknown.as_bytes(), Some(1i32), &FILES)
                .err()
                .is_some()
        );
        let failed = "Error: Invalid value for '-p'\n";
        assert!(
            parse_docstrfmt(b"", failed.as_bytes(), Some(2i32), &FILES)
                .err()
                .is_some()
        );
        let crashed =
            "SyntaxError: invalid syntax:\n3 files was checked.\nDone, but 1 error occurred\n";
        assert!(
            parse_docstrfmt(b"", crashed.as_bytes(), Some(1i32), &FILES)
                .err()
                .is_some()
        );
        let miscount = "File '/w/a.rst' could be reformatted.\n2 out of 3 files could be reformatted.\nDone! \u{1f389}\n";
        assert!(
            parse_docstrfmt(b"", miscount.as_bytes(), Some(1i32), &FILES)
                .err()
                .is_some()
        );
        assert!(
            parse_docstrfmt(&[0xff], b"", Some(0i32), &FILES)
                .err()
                .is_some()
        );
    }
}
