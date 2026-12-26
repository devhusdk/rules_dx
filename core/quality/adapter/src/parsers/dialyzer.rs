use crate::{ColumnEncoding, TextPosition, ToolSeverity};

use super::common::{FileFinding, ParseError, as_text, code_name, expect_harmless, finding};

const TOOL: &str = "dialyzer";

const HARMLESS: &[&str] = &[
    "Proceeding with analysis...",
    "done (passed successfully)",
    "done (warnings were emitted)",
    "done in ",
];

#[derive(Clone, Copy)]
enum Block {
    Dependency,
    None,
    Owned,
    Unknown(&'static str),
}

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
    let mut block = Block::None;
    let mut warned = false;
    for line in out.lines().map(str::trim_end) {
        if line.is_empty() {
            block = Block::None;
            continue;
        }
        if !line.starts_with(' ') {
            block = match line {
                "Unknown functions:" => Block::Unknown("function"),
                "Unknown types:" => Block::Unknown("type"),
                _ => Block::None,
            };
            if matches!(block, Block::Unknown(_)) {
                continue;
            }
            let Some((file, row, column, message)) = header(line) else {
                expect_harmless(TOOL, line, HARMLESS)?;
                continue;
            };
            warned = true;
            block = Block::Dependency;
            if let Some(owned_file) = resolve(&owned, file) {
                block = Block::Owned;
                findings.push(located_finding(owned_file, row, column, message));
            }
            continue;
        }
        match block {
            Block::Dependency => {}
            Block::None => expect_harmless(TOOL, line, HARMLESS)?,
            Block::Owned if line.trim_start().starts_with("done in ") => block = Block::None,
            Block::Owned => {
                if let Some(last) = findings.last_mut() {
                    last.finding.message.push(' ');
                    last.finding.message.push_str(line.trim());
                }
            }
            Block::Unknown(what) => {
                let Some((name, file, row, column)) = reference(line.trim()) else {
                    expect_harmless(TOOL, line, HARMLESS)?;
                    continue;
                };
                warned = true;
                if let Some(owned_file) = resolve(&owned, file) {
                    findings.push(finding(
                        TOOL,
                        owned_file,
                        format!("unknown_{what}"),
                        format!("Unknown {what} {name}"),
                        ToolSeverity::Warning,
                        TextPosition { line: row, column },
                        ColumnEncoding::Scalars,
                    ));
                }
            }
        }
    }
    if code == Some(2i32) && !warned {
        return Err(ParseError::shape(
            TOOL,
            format!("exit 2 without a warning: {}", failure(out)),
        ));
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
    let (place, message) = line.split_once(": ")?;
    let (file, row, column) = trailing_number(place).map(|_| placed(place))?;
    Some((file, row, column, message.trim()))
}

fn reference(line: &str) -> Option<(&str, &str, u64, u64)> {
    let (name, inside) = line.split_once(" (")?;
    let (file, row, column) = placed(inside.strip_suffix(')')?);
    Some((name, file, row, column))
}

fn placed(place: &str) -> (&str, u64, u64) {
    let Some((before, last)) = trailing_number(place) else {
        return (place, 0, 0);
    };
    trailing_number(before).map_or((before, last, 0), |(file, row)| (file, row, last))
}

fn trailing_number(place: &str) -> Option<(&str, u64)> {
    let (before, last) = place.rsplit_once(':')?;
    Some((before, last.parse().ok()?))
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
    fn dialyzer_keeps_its_run_time_out_of_the_last_warning() {
        let out = "  Proceeding with analysis...\nbad.erl:3:2: Function f/0 has no local return\n done in 0m0.05s\ndone (warnings were emitted)\n";
        let found = parse_dialyzer(out.as_bytes(), Some(2i32), &["bad.erl"]).expect("parsed");
        let messages: Vec<_> = found
            .iter()
            .map(|entry| entry.finding.message.as_str())
            .collect();
        assert_eq!(messages, vec!["Function f/0 has no local return"]);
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
        assert_eq!(found[0].finding.start, TextPosition { line: 7, column: 0 });
        assert_eq!(found[1].finding.rule_id, "unmatched_return");
    }

    #[test]
    fn dialyzer_names_the_rule_after_the_kind_of_warning() {
        for (message, rule) in [
            ("Function f/0 has no local return", "no_return"),
            (
                "Fun application with arguments (1) will never return since it differs in the 1st argument from the success typing arguments: (atom())",
                "no_return",
            ),
            ("The call a:f(1) breaks the contract (atom()) -> ok", "call"),
            (
                "The call a:f(1) does not have an opaque term of type a:t() as 1st argument",
                "call",
            ),
            (
                "Invalid type specification for function a:f/1. The success typing is a:f(1) -> ok",
                "invalid_contract",
            ),
            (
                "The contract a:f(1) -> ok cannot be right because the inferred return is error",
                "invalid_contract",
            ),
            ("The pattern 2 can never match the type 1", "pattern_match"),
            (
                "The pattern _ can never be matched since previous clauses cover it",
                "pattern_match",
            ),
            ("No clause will ever match the type 1", "pattern_match"),
            (
                "Expression produces a value of type x, but this value is unmatched",
                "unmatched_return",
            ),
            ("Guard test is_atom(X::1) can never succeed", "dialyzer"),
        ] {
            let out = format!("a.erl:7:3: {message}\n");
            let found = parse_dialyzer(out.as_bytes(), Some(2i32), &["a.erl"]).expect("parsed");
            assert_eq!(found[0].finding.rule_id, rule, "{message}");
            assert_eq!(found[0].finding.message, message);
            assert_eq!(
                found[0].finding.severity,
                ToolSeverity::Warning,
                "{message}"
            );
        }
    }

    #[test]
    fn dialyzer_places_every_location_form() {
        for (line, position) in [
            ("a.erl:7:3: Function f/0 has no local return", (7, 3)),
            ("a.erl:7: Function f/0 has no local return", (7, 0)),
            ("a.erl:0: Function f/0 has no local return", (0, 0)),
            (
                "C:/b/execroot/a.erl:7:3: Function f/0 has no local return",
                (7, 3),
            ),
            ("Unknown functions:\n  foo:bar/1 (a.erl:7:3)", (7, 3)),
            ("Unknown functions:\n  foo:bar/1 (a.erl:7)", (7, 0)),
            ("Unknown functions:\n  foo:bar/1 (a.erl)", (0, 0)),
            ("Unknown types:\n  foo:t/0 (C:/b/execroot/a.erl)", (0, 0)),
            ("Unknown types:\n  foo:t/0 (C:/b/execroot/a.erl:7)", (7, 0)),
        ] {
            let out = format!(
                "  Proceeding with analysis... done in 0m0.08s\n\n{line}\ndone (warnings were emitted)\n"
            );
            let found = parse_dialyzer(out.as_bytes(), Some(2i32), &["a.erl"]).expect("parsed");
            let places: Vec<(&str, u64, u64)> = found
                .iter()
                .map(|entry| {
                    let start = entry.finding.start;
                    (entry.file.as_str(), start.line, start.column)
                })
                .collect();
            assert_eq!(places, [("a.erl", position.0, position.1)], "{line}");
        }
    }

    #[test]
    fn dialyzer_fails_on_a_line_it_does_not_know() {
        for line in [
            "a.erl: Function f/0 has no local return",
            "Unknown behaviours:",
            "  Something else",
            "Unknown functions:\n  foo:bar/1",
        ] {
            let out = format!("  Proceeding with analysis...\n{line}\n done in 0m0.08s\n");
            let result = parse_dialyzer(out.as_bytes(), Some(2i32), &["a.erl"]);
            assert!(result.err().is_some(), "{line}");
        }
    }

    #[test]
    fn dialyzer_clean_run_has_no_findings() {
        let out = "  Proceeding with analysis...\n done in 0m0.03s\ndone (passed successfully)\n";
        let actual = parse_dialyzer(out.as_bytes(), Some(0i32), &["a.erl"]).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn dialyzer_exit_two_needs_a_warning_somewhere() {
        const RAN: &str = "  Proceeding with analysis... done in 0m0.08s\n";
        for (warnings, understood) in [
            ("", false),
            ("Unknown functions:\n", false),
            ("dep.erl:9:1: Function x/0 has no local return\n", true),
            ("Unknown functions:\n  lists:nope/0 (dep.erl:2:3)\n", true),
        ] {
            let out = format!("{RAN}{warnings}done (warnings were emitted)\n");
            let result = parse_dialyzer(out.as_bytes(), Some(2i32), &["a.erl"]);
            assert_eq!(
                result.ok().map(|found| found.len()),
                understood.then_some(0),
                "{warnings}"
            );
        }
        assert!(parse_dialyzer(b"", Some(2i32), &["a.erl"]).err().is_some());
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
