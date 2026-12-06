//! Parser for dialyzer output.

use crate::{ColumnEncoding, TextPosition, ToolSeverity};

use super::common::{FileFinding, ParseError, as_text, code_name, finding};

const TOOL: &str = "dialyzer";

/// Parses dialyzer.
///
/// # Errors
///
/// Returns an error when the input is malformed.
#[inline]
pub fn parse_dialyzer(
    stdout: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let out = as_text(TOOL, stdout)?;
    if !matches!(code, Some(0i32 | 2i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {}: {}", code_name(code), failure(out)),
        ));
    }
    let mut owned: Vec<&str> = files.to_vec();
    owned.sort_unstable();
    let mut findings: Vec<FileFinding> = Vec::new();
    let mut unknown: Option<&'static str> = None;
    let mut open = false;
    for line in out.lines().map(str::trim_end) {
        if line.trim().is_empty() {
            open = false;
            continue;
        }
        if !line.starts_with(' ') {
            unknown = match line {
                "Unknown functions:" => Some("unknown_function"),
                "Unknown types:" => Some("unknown_type"),
                _ => None,
            };
            open = false;
            if unknown.is_none()
                && let Some((file, row, column, message)) = header(line)
                && let Some(owned_file) = resolve(&owned, file)
            {
                open = true;
                findings.push(located_finding(owned_file, row, column, message));
            }
            continue;
        }
        if let Some(rule) = unknown {
            if let Some((name, file, row, column)) = reference(line.trim())
                && let Some(owned_file) = resolve(&owned, file)
            {
                let what = if rule == "unknown_type" {
                    "type"
                } else {
                    "function"
                };
                findings.push(finding(
                    TOOL,
                    owned_file,
                    rule.to_owned(),
                    format!("Unknown {what} {name}"),
                    ToolSeverity::Warning,
                    TextPosition { line: row, column },
                    ColumnEncoding::Scalars,
                ));
            }
            continue;
        }
        if open && let Some(last) = findings.last_mut() {
            last.finding.message.push(' ');
            last.finding.message.push_str(line.trim());
        }
    }
    findings.sort_by(|left, right| {
        (
            &left.file,
            left.finding.start.line,
            left.finding.start.column,
            &left.finding.rule_id,
        )
            .cmp(&(
                &right.file,
                right.finding.start.line,
                right.finding.start.column,
                &right.finding.rule_id,
            ))
    });
    Ok(findings)
}

pub(super) fn resolve<'input>(owned: &[&'input str], reported: &str) -> Option<&'input str> {
    let ends_with_path = |whole: &str, tail: &str| {
        whole == tail
            || whole
                .strip_suffix(tail)
                .is_some_and(|head| head.ends_with('/'))
    };
    owned
        .iter()
        .copied()
        .filter(|path| ends_with_path(reported, path))
        .max_by_key(|path| path.len())
        .or_else(|| {
            owned
                .iter()
                .copied()
                .find(|path| ends_with_path(path, reported))
        })
}

fn failure(out: &str) -> String {
    let text = out
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("Proceeding with analysis"))
        .take_while(|line| !line.starts_with("Last messages in the log cache"))
        .collect::<Vec<_>>()
        .join("; ");
    if text.is_empty() {
        "no output".to_owned()
    } else {
        text
    }
}

fn header(line: &str) -> Option<(&str, u64, u64, &str)> {
    let (file, rest) = line.split_once(':')?;
    if file.is_empty() || file.contains(char::is_whitespace) {
        return None;
    }
    let (row_text, after_row) = rest.split_once(':')?;
    let row: u64 = row_text.parse().ok()?;
    if let Some((column_text, message)) = after_row.split_once(": ")
        && let Ok(column) = column_text.parse::<u64>()
    {
        return Some((file, row, column.max(1), message.trim()));
    }
    let message = after_row.strip_prefix(' ')?;
    Some((file, row, 1, message.trim()))
}

fn reference(line: &str) -> Option<(&str, &str, u64, u64)> {
    let (name, inside) = line.split_once(" (")?;
    let place = inside.strip_suffix(')')?;
    let mut parts = place.rsplitn(3, ':');
    let last = parts.next()?.parse::<u64>().ok()?;
    let middle = parts.next()?;
    match parts.next() {
        Some(file) => Some((name, file, middle.parse().ok()?, last.max(1))),
        None => Some((name, middle, last, 1)),
    }
}

fn located_finding(file: &str, row: u64, column: u64, message: &str) -> FileFinding {
    finding(
        TOOL,
        file,
        rule_for(message).to_owned(),
        message.to_owned(),
        ToolSeverity::Warning,
        TextPosition { line: row, column },
        ColumnEncoding::Scalars,
    )
}

fn rule_for(message: &str) -> &'static str {
    if message.contains("no local return") || message.contains("will never return") {
        "no_return"
    } else if message.contains("breaks the contract") || message.starts_with("The call ") {
        "call"
    } else if message.contains("type specification") || message.contains("contract") {
        "invalid_contract"
    } else if message.contains("never match")
        || message.contains("never be matched")
        || message.contains("will ever match")
    {
        "pattern_match"
    } else if message.contains("unmatched") {
        "unmatched_return"
    } else {
        "dialyzer"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WARNINGS: &str = "  Proceeding with analysis...\nbad.erl:3:2: Invalid type specification for function bad:g/1.\n The success typing is bad:g(number()) -> number()\n But the spec is bad:g(integer()) -> atom()\n The return types do not overlap\nbad.erl:5:1: Function f/0 has no local return\nbad.erl:5:18: The pattern 2 can never match the type 1\ndep.erl:9:1: Function x/0 has no local return\nUnknown functions:\n  crypto:hash/2 (bad.erl:6:8)\n  foo:bar/1 (bad.erl:5:31)\n  lists:nope/0 (dep.erl:2:3)\n done in 0m0.08s\ndone (warnings were emitted)\n";

    #[test]
    fn dialyzer_reports_owned_warnings_with_rules_and_continuations() {
        let found = parse_dialyzer(WARNINGS.as_bytes(), Some(2i32), &["bad.erl"]).expect("parsed");
        let seen: Vec<_> = found
            .iter()
            .map(|entry| {
                (
                    entry.finding.start.line,
                    entry.finding.start.column,
                    entry.finding.rule_id.as_str(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                (3, 2, "invalid_contract"),
                (5, 1, "no_return"),
                (5, 18, "pattern_match"),
                (5, 31, "unknown_function"),
                (6, 8, "unknown_function"),
            ]
        );
        assert!(
            found[0]
                .finding
                .message
                .contains("But the spec is bad:g(integer()) -> atom()")
        );
        assert_eq!(found[3].finding.message, "Unknown function foo:bar/1");
        assert!(found.iter().all(|entry| entry.file == "bad.erl"));
    }

    #[test]
    fn dialyzer_reports_unknown_types() {
        let out = "  Proceeding with analysis...\nUnknown types:\n  foo:t/0 (and.erl:3:14)\n done in 0m0.05s\n";
        let found = parse_dialyzer(out.as_bytes(), Some(2i32), &["and.erl"]).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finding.rule_id, "unknown_type");
        assert_eq!(found[0].finding.start.column, 14);
    }

    #[test]
    fn dialyzer_reads_line_only_locations_and_call_rules() {
        let out = "a.erl:7: The call lists:map(1,2) breaks the contract (fun(),[any()]) -> [any()]\na.erl:8:3: Expression produces a value of type x, but this value is unmatched\n";
        let found = parse_dialyzer(out.as_bytes(), Some(2i32), &["a.erl"]).expect("parsed");
        assert_eq!(found[0].finding.rule_id, "call");
        assert_eq!(found[0].finding.start.column, 1);
        assert_eq!(found[1].finding.rule_id, "unmatched_return");
    }

    #[test]
    fn dialyzer_clean_run_has_no_findings() {
        let out = "  Proceeding with analysis...\n done in 0m0.03s\ndone (passed successfully)\n";
        let actual = parse_dialyzer(out.as_bytes(), Some(0i32), &["a.erl"]).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn dialyzer_failure_names_the_beam() {
        let out = "  Proceeding with analysis...\ndialyzer: Analysis failed with error:\nCould not scan the following file(s):\n  Could not get Core Erlang code for: /s/nd.beam\n\nLast messages in the log cache:\n  Reading files and computing callgraph... \n";
        let err = parse_dialyzer(out.as_bytes(), Some(1i32), &["and.erl"]).expect_err("failed");
        assert!(err.to_string().contains("/s/nd.beam"), "{err}");
        assert!(!err.to_string().contains("log cache"), "{err}");
        assert!(parse_dialyzer(b"", None, &[]).err().is_some());
    }

    #[test]
    fn dialyzer_resolves_reported_paths_to_owned_sources() {
        let out = "/b/execroot/pkg/lib/b/worker.ex:3:2: Function f/0 has no local return\npkg/lib/a/worker.ex:4:1: Function g/0 has no local return\n/b/execroot/dep/lib/worker.ex:9:1: Function x/0 has no local return\nUnknown functions:\n  'Elixir.Foo':bar/1 (/b/execroot/pkg/lib/a/worker.ex:7:5)\n  'Elixir.Baz':q/0 (/b/external/dep/lib/other.ex:1:1)\n";
        let owned = ["pkg/lib/b/worker.ex", "pkg/lib/a/worker.ex"];
        let found = parse_dialyzer(out.as_bytes(), Some(2i32), &owned).expect("parsed");
        let seen: Vec<_> = found
            .iter()
            .map(|entry| (entry.file.as_str(), entry.finding.start.line))
            .collect();
        assert_eq!(
            seen,
            vec![
                ("pkg/lib/a/worker.ex", 4),
                ("pkg/lib/a/worker.ex", 7),
                ("pkg/lib/b/worker.ex", 3),
            ]
        );
        assert_eq!(
            found[1].finding.message,
            "Unknown function 'Elixir.Foo':bar/1"
        );
    }

    #[test]
    fn dialyzer_bare_basenames_resolve_to_the_first_owned_path() {
        let out = "bad.erl:3:2: Function f/0 has no local return\ndep.erl:9:1: Function x/0 has no local return\n";
        let owned = ["z/bad.erl", "a/bad.erl"];
        let found = parse_dialyzer(out.as_bytes(), Some(2i32), &owned).expect("parsed");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "a/bad.erl");
    }
}
