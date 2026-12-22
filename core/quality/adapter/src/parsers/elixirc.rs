use super::common::{FileFinding, ParseError, as_text, finding, require_error};
use crate::ToolSeverity;
use crate::{ColumnEncoding, TextPosition};

const TOOL: &str = "elixirc";

const LATIN1: &str = "native name encoding of latin1";

struct Report<'input> {
    message: &'input str,
    places: Vec<(&'input str, TextPosition)>,
    severity: ToolSeverity,
}

fn owned<'input>(path: &str, files: &[&'input str]) -> Option<&'input str> {
    if let Some(file) = files.iter().copied().find(|file| *file == path) {
        return Some(file);
    }
    let mut matches = files
        .iter()
        .copied()
        .filter(|file| file.ends_with(&format!("/{path}")));
    match (matches.next(), matches.next()) {
        (Some(file), None) => Some(file),
        _ => None,
    }
}

fn place(text: &str) -> (&str, TextPosition) {
    let mut parts = text.split(':').map(str::trim);
    let path = parts.next().unwrap_or_default();
    let mut number = || parts.next().and_then(|part| part.parse().ok()).unwrap_or(1);
    let line = number();
    let column = number();
    (path, TextPosition { column, line })
}

fn reports(text: &str) -> Vec<Report<'_>> {
    let mut found: Vec<Report<'_>> = Vec::new();
    for line in text.lines().map(str::trim) {
        let header = [
            ("warning: ", ToolSeverity::Warning),
            ("error: ", ToolSeverity::Error),
        ]
        .into_iter()
        .find_map(|(word, severity)| Some((severity, line.strip_prefix(word)?)));
        if let Some((severity, message)) = header {
            found.push(Report {
                message,
                places: Vec::new(),
                severity,
            });
        } else if let (Some(report), Some(at)) =
            (found.last_mut(), line.strip_prefix("\u{2514}\u{2500} "))
        {
            report.places.push(place(at));
        }
    }
    found.retain(|report| !report.message.contains(LATIN1));
    found
}

#[inline]
pub fn parse_elixirc(
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, output)?;
    let mut findings = Vec::new();
    for mut report in reports(text) {
        let failed = report.severity == ToolSeverity::Error;
        if report.places.is_empty() {
            let Some(file) = files.first().copied().filter(|_| !failed) else {
                return Err(ParseError::shape(
                    TOOL,
                    format!("error without a location: {}", report.message),
                ));
            };
            let start = TextPosition { column: 1, line: 1 };
            report.places.push((file, start));
        }
        for (path, start) in report.places {
            let Some(file) = owned(path, files) else {
                if failed {
                    return Err(ParseError::UnknownFile {
                        path: path.to_owned(),
                        tool: TOOL,
                    });
                }
                continue;
            };
            findings.push(finding(
                TOOL,
                file,
                String::new(),
                report.message.to_owned(),
                report.severity,
                start,
                ColumnEncoding::Scalars,
            ));
        }
    }
    require_error(TOOL, &findings, code, text)?;
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "lib/x.ex";

    const WARNINGS: &str = "    warning: variable \"unused\" is unused (if the variable is not meant to be used, prefix it with an underscore)
    \u{2502}
  3 \u{2502}     unused = 1
    \u{2502}     ~~~~~~
    \u{2502}
    \u{2514}\u{2500} lib/x.ex:3:5: Dxx.run/1

    warning: function other/0 is unused
    \u{2502}
  9 \u{2502}   defp other do
    \u{2502}        ~
    \u{2502}
    \u{2514}\u{2500} lib/x.ex:9:8: Dxx (module)

";

    #[test]
    fn elixirc_reports_unused_variables_and_functions() {
        let found = parse_elixirc(WARNINGS.as_bytes(), Some(0i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].file, FILE);
        assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
        assert_eq!(found[0].finding.start.line, 3);
        assert_eq!(found[0].finding.start.column, 5);
        assert!(
            found[0]
                .finding
                .message
                .starts_with("variable \"unused\" is unused")
        );
        assert_eq!(found[1].finding.start.line, 9);
        assert_eq!(found[1].finding.message, "function other/0 is unused");
    }

    #[test]
    fn elixirc_reports_errors_and_ignores_the_trace() {
        let text = "== Compilation error in file lib/x.ex ==
** (SyntaxError) invalid syntax found on lib/x.ex:4:3:
    error: syntax error before: end
    \u{2502}
  4 \u{2502}   end
    \u{2502}   ^
    \u{2502}
    \u{2514}\u{2500} lib/x.ex:4:3
    (elixir 1.20.4) lib/kernel/parallel_compiler.ex:548: anonymous fn/5 in Kernel.ParallelCompiler.spawn_workers/8
";
        let found = parse_elixirc(text.as_bytes(), Some(1i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.start.line, 4);
        assert_eq!(found[0].finding.message, "syntax error before: end");
    }

    #[test]
    fn elixirc_skips_the_latin1_launcher_warning() {
        let text = format!(
            "warning: the VM is running with native name encoding of latin1 which may cause Elixir to malfunction\n\n{WARNINGS}"
        );
        let found = parse_elixirc(text.as_bytes(), Some(0i32), &[FILE]).expect("parsed");
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn elixirc_reports_a_warning_at_every_place_it_names() {
        let undefined =
            "Gone.run/0 is undefined (module Gone is not available or is yet to be defined)";
        let single = format!("    warning: {undefined}\n    \u{2502}\n");
        for (places, wanted) in [
            (
                "    \u{2514}\u{2500} lib/x.ex:3:10: Dxx.run/1\n    \u{2514}\u{2500} lib/y.ex:7: Dxy.run/1\n",
                vec![("lib/x.ex", 3, 10), ("lib/y.ex", 7, 1)],
            ),
            (
                "\u{2514}\u{2500} lib/y.ex: Dxy (module)\n",
                vec![("lib/y.ex", 1, 1)],
            ),
            ("\n", vec![("lib/x.ex", 1, 1)]),
        ] {
            let text = format!("{single}{places}\n{WARNINGS}");
            let found =
                parse_elixirc(text.as_bytes(), Some(0i32), &[FILE, "lib/y.ex"]).expect("parsed");
            let actual: Vec<(&str, u64, u64)> = found
                .iter()
                .filter(|entry| entry.finding.message == undefined)
                .map(|entry| {
                    (
                        entry.file.as_str(),
                        entry.finding.start.line,
                        entry.finding.start.column,
                    )
                })
                .collect();
            assert_eq!(actual, wanted);
            assert_eq!(found.len(), wanted.len() + 2);
        }
    }

    #[test]
    fn elixirc_shows_an_exception_raised_while_compiling() {
        let raised = "** (RuntimeError) no config for :test";
        let text = format!(
            "{WARNINGS}\n== Compilation error in file lib/x.ex ==\n{raised}\n    lib/x.ex:3: (module)\n"
        );
        let message = parse_elixirc(text.as_bytes(), Some(1i32), &[FILE])
            .expect_err("a failed compile")
            .to_string();
        assert!(message.contains(raised), "{message}");
    }

    #[test]
    fn elixirc_maps_a_shortened_path_to_the_checked_source() {
        let found = parse_elixirc(
            WARNINGS.as_bytes(),
            Some(0i32),
            &["pkg/lib/x.ex", "pkg/lib/y.ex"],
        )
        .expect("parsed");
        assert_eq!(found[0].file, "pkg/lib/x.ex");
    }

    #[test]
    fn elixirc_drops_foreign_warnings_and_fails_on_foreign_errors() {
        let actual = parse_elixirc(WARNINGS.as_bytes(), Some(0i32), &["lib/y.ex"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        let error =
            "    error: undefined function foo/1\n    \u{2514}\u{2500} lib/other.ex:3:5: E.f/1\n";
        assert!(
            parse_elixirc(error.as_bytes(), Some(1i32), &[FILE])
                .err()
                .is_some()
        );
    }

    #[test]
    fn elixirc_fails_closed() {
        let actual = parse_elixirc(b"", Some(0i32), &[FILE]).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
        assert!(parse_elixirc(b"", Some(1i32), &[FILE]).err().is_some());
        assert!(parse_elixirc(b"", None, &[FILE]).err().is_some());
        assert!(
            parse_elixirc(b"compile failed\n", Some(1i32), &[FILE])
                .err()
                .is_some()
        );
        assert!(
            parse_elixirc(b"    error: boom\n", Some(1i32), &[FILE])
                .err()
                .is_some()
        );
        assert!(parse_elixirc(&[0xff], Some(1i32), &[FILE]).err().is_some());
    }
}
