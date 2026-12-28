use quality_finding::{ColumnEncoding, TextPosition, ToolSeverity};

use quality_finding::common::{FileFinding, ParseError, as_text, code_name, excerpt, finding};

const TOOL: &str = "sorbet";

const URL_PREFIX: &str = " https://srb.help/";

#[inline]
pub fn parse_sorbet(
    output: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, output)?;
    match code {
        Some(0i32) => return Ok(Vec::new()),
        Some(100i32) => {}
        _ => {
            return Err(ParseError::shape(
                TOOL,
                format!("exit {}: {}", code_name(code), excerpt(text)),
            ));
        }
    }
    let mut headers = 0usize;
    let mut counted: Option<usize> = None;
    let mut findings: Vec<FileFinding> = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with(char::is_whitespace) {
            continue;
        }
        if let Some(count) = line.strip_prefix("Errors: ") {
            counted = Some(count.trim().parse().map_err(|error| {
                ParseError::shape(TOOL, format!("malformed error count: {line}: {error}"))
            })?);
            continue;
        }
        let Some((path, number, raw)) = header(line) else {
            continue;
        };
        headers += 1;
        if !files.contains(&path) {
            continue;
        }
        let url = raw
            .rfind(URL_PREFIX)
            .and_then(|at| raw.split_at_checked(at))
            .and_then(|(head, from)| Some((head, from.strip_prefix(URL_PREFIX)?)));
        let (message, rule) = match url {
            Some((head, tail)) if !tail.is_empty() => (head.trim_end(), format!("sorbet/{tail}")),
            _ => (raw, "sorbet/error".to_owned()),
        };
        findings.push(finding(
            TOOL,
            path,
            rule,
            message.to_owned(),
            ToolSeverity::Error,
            TextPosition {
                line: number,
                column: 1,
            },
            ColumnEncoding::Scalars,
        ));
    }
    match counted {
        Some(count) if count == headers && headers > 0 => {}
        _ => {
            return Err(ParseError::shape(
                TOOL,
                format!(
                    "exit 100 with {headers} error line(s) and count {counted:?}: {}",
                    excerpt(text)
                ),
            ));
        }
    }
    findings.sort_by(|left, right| {
        (&left.file, left.finding.start.line).cmp(&(&right.file, right.finding.start.line))
    });
    Ok(findings)
}

fn header(line: &str) -> Option<(&str, u64, &str)> {
    located(line, ":").or_else(|| located(line, "#L"))
}

fn located<'a>(line: &'a str, separator: &str) -> Option<(&'a str, u64, &'a str)> {
    for (at, _) in line.match_indices(separator) {
        let Some(rest) = line.get(at + separator.len()..) else {
            continue;
        };
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let Some((number, after)) = rest.split_at_checked(digits) else {
            continue;
        };
        if let Some(body) = after.strip_prefix(": ")
            && digits > 0
            && at > 0
        {
            return Some((line.get(..at)?, number.parse().ok()?, body));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const ERRORS: &str = "/s/lib/a.rb:10: Unable to resolve constant `Foo` https://srb.help/5002\n    10 |Foo::Bar\n        ^^^\n\n/s/lib/a.rb:6: Expected `String` but found `Integer` for method result type https://srb.help/7005\n     6 |    x\n            ^\n  Expected `String` for result type of method `f`:\n    /s/lib/a.rb:5:\n     5 |  def f(x)\n          ^^^^^^^^\n\n/s/dx-sorbet/dep/d.rb:3: dep https://srb.help/7003\n     3 |x\n\nErrors: 3\n";

    #[test]
    fn sorbet_reports_owned_headers_sorted_and_skips_context() {
        let found =
            parse_sorbet(ERRORS.as_bytes(), Some(100i32), &["/s/lib/a.rb"]).expect("parsed");
        let seen: Vec<_> = found
            .iter()
            .map(|entry| {
                (
                    entry.file.as_str(),
                    entry.finding.start.line,
                    entry.finding.rule_id.as_str(),
                    entry.finding.message.as_str(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                (
                    "/s/lib/a.rb",
                    6,
                    "sorbet/7005",
                    "Expected `String` but found `Integer` for method result type"
                ),
                (
                    "/s/lib/a.rb",
                    10,
                    "sorbet/5002",
                    "Unable to resolve constant `Foo`"
                ),
            ]
        );
        assert!(
            found
                .iter()
                .all(|entry| entry.finding.severity == ToolSeverity::Error)
        );
    }

    #[test]
    fn sorbet_clean_and_dependency_only_runs_have_no_findings() {
        let actual =
            parse_sorbet(b"No errors! Great job.\n", Some(0i32), &["/s/a.rb"]).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
        let dependency_only = parse_sorbet(ERRORS.as_bytes(), Some(100i32), &["/s/other.rb"])
            .expect("dependency only");
        assert!(dependency_only.is_empty(), "{dependency_only:?}");
    }

    #[test]
    fn sorbet_unrecognised_output_fails_the_run() {
        assert!(parse_sorbet(b"", Some(100i32), &[]).err().is_some());
        assert!(parse_sorbet(b"boom\n", Some(1i32), &[]).err().is_some());
        assert!(parse_sorbet(b"boom\n", None, &[]).err().is_some());
        assert!(
            parse_sorbet(b"Errors: 1\n", Some(100i32), &["/s/a.rb"])
                .err()
                .is_some()
        );
        assert!(
            parse_sorbet(
                b"nonexist.rb: File Not Found https://srb.help/1004\nErrors: 1\n",
                Some(100i32),
                &["nonexist.rb"]
            )
            .err()
            .is_some()
        );
        assert!(
            parse_sorbet(
                b"/s/a.rb:1: m https://srb.help/1\nErrors: 2\n",
                Some(100i32),
                &["/s/a.rb"]
            )
            .err()
            .is_some()
        );
        assert!(
            parse_sorbet(b"/s/a.rb:1: m\nErrors: x\n", Some(100i32), &["/s/a.rb"])
                .err()
                .is_some()
        );
    }

    #[test]
    fn sorbet_counts_errors_located_in_its_bundled_rbi_files() {
        let found = parse_sorbet(
            b"https://github.com/sorbet/sorbet/tree/abc/rbi/stdlib/webrick.rbi#L1108: Duplicate type member `Elem` https://srb.help/4011\n/s/a.rb:2: m https://srb.help/7003\nErrors: 2\n",
            Some(100i32),
            &["/s/a.rb"],
        )
        .expect("parsed");
        let files: Vec<_> = found.iter().map(|entry| entry.file.as_str()).collect();
        assert_eq!(files, vec!["/s/a.rb"]);
    }

    #[test]
    fn sorbet_headers_without_a_url_use_the_generic_rule() {
        let found = parse_sorbet(
            b"/s/a b.rb:2: plain message\nErrors: 1\n",
            Some(100i32),
            &["/s/a b.rb"],
        )
        .expect("parsed");
        assert_eq!(found[0].finding.rule_id, "sorbet/error");
        assert_eq!(found[0].finding.message, "plain message");
    }
}
