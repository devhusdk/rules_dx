use quality_finding::common::FileFinding;

use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "perlcritic";

pub const REASONLESS_NO_CRITIC: &str = "guard/reasonless_no_critic";
pub const WARNINGS_NOT_FATAL: &str = "guard/warnings_not_fatal";

struct Heredoc {
    end: String,
    indented: bool,
}

struct UseWarnings {
    args: String,
    column: usize,
    line: usize,
}

#[must_use]
pub fn perl_guard(file: &str, source: &str) -> Vec<FileFinding> {
    let mut findings = Vec::new();
    let mut heredocs: Vec<Heredoc> = Vec::new();
    let mut pod = false;
    let mut open: Option<UseWarnings> = None;
    for (line, text) in source.lines().enumerate() {
        if let Some(heredoc) = heredocs.first() {
            let body = if heredoc.indented {
                text.trim_start()
            } else {
                text
            };
            if body == heredoc.end {
                drop(heredocs.remove(0));
            }
            continue;
        }
        if pod || starts_pod(text) {
            pod = !text.starts_with("=cut");
            continue;
        }
        if matches!(text.trim_end(), "__END__" | "__DATA__") {
            break;
        }
        let (code, comment) = split_comment(text);
        if comment.is_some_and(reasonless_no_critic) {
            findings.push(finding(
                file,
                line,
                code.len(),
                REASONLESS_NO_CRITIC,
                "a `## no critic (Policy)` needs a reason: add `# <why>` after the policy list",
            ));
        }
        heredocs = heredoc_ends(code);
        let mut rest = code;
        loop {
            if let Some(mut used) = open.take() {
                let Some((args, after)) = rest.split_once(';') else {
                    used.args.push_str(rest);
                    used.args.push(' ');
                    open = Some(used);
                    break;
                };
                used.args.push_str(args);
                if !fatal_all(&used.args) {
                    findings.push(finding(
                        file,
                        used.line,
                        used.column,
                        WARNINGS_NOT_FATAL,
                        "`use warnings` lets the program run on: write `use warnings FATAL => 'all';`",
                    ));
                }
                rest = after;
            }
            let Some((before, args)) = use_warnings(rest) else {
                break;
            };
            open = Some(UseWarnings {
                args: String::new(),
                column: code.len() - rest.len() + before,
                line,
            });
            rest = args;
        }
    }
    findings
}

fn starts_pod(text: &str) -> bool {
    text.strip_prefix('=')
        .is_some_and(|name| name.starts_with(|ch: char| ch.is_ascii_alphabetic()))
}

fn split_comment(text: &str) -> (&str, Option<&str>) {
    let start = text
        .match_indices('#')
        .map(|(at, _)| text.split_at(at))
        .find(|parts| parts.0.is_empty() || parts.0.ends_with(char::is_whitespace));
    start.map_or((text, None), |(code, comment)| (code, Some(comment)))
}

fn reasonless_no_critic(comment: &str) -> bool {
    let policies = comment
        .strip_prefix("##")
        .and_then(|rest| rest.trim_start().strip_prefix("no"))
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .and_then(|rest| rest.trim_start().strip_prefix("critic"))
        .map(str::trim_start);
    let Some(policies) = policies else {
        return false;
    };
    let list = policies
        .strip_prefix("qw")
        .map_or(policies, str::trim_start);
    let mut chars = list.chars();
    let close = match chars.next() {
        Some('(') => ')',
        Some('[') => ']',
        Some(quote @ ('"' | '\'')) => quote,
        _ => return false,
    };
    chars
        .as_str()
        .split_once(close)
        .is_none_or(|(_, reason)| !reason.contains(char::is_alphanumeric))
}

fn heredoc_ends(code: &str) -> Vec<Heredoc> {
    code.split("<<")
        .skip(1)
        .filter_map(|tail| {
            let (indented, tail) = tail
                .strip_prefix('~')
                .map_or((false, tail), |body| (true, body));
            let quote = tail.chars().next().filter(|ch| ['"', '\''].contains(ch));
            let end = if let Some(quote) = quote {
                tail.split(quote).nth(1)?
            } else {
                let after = tail.trim_start_matches(is_word);
                tail.strip_suffix(after)?
            };
            let shift = quote.is_none() && end.starts_with(|ch: char| ch.is_ascii_digit());
            (!end.is_empty() && !shift).then(|| Heredoc {
                end: end.to_owned(),
                indented,
            })
        })
        .collect()
}

fn use_warnings(code: &str) -> Option<(usize, &str)> {
    code.match_indices("use").find_map(|(at, word)| {
        let (before, statement) = code.split_at(at);
        let args = statement
            .strip_prefix(word)
            .filter(|rest| rest.starts_with(char::is_whitespace))?
            .trim_start()
            .strip_prefix("warnings")?;
        let starts_statement =
            before.trim_end().is_empty() || before.trim_end().ends_with([';', '{', '}']);
        (starts_statement && !args.starts_with(|ch: char| is_word(ch) || ch == ':'))
            .then_some((at, args))
    })
}

fn fatal_all(args: &str) -> bool {
    let mut words = args
        .split(|ch: char| !is_word(ch))
        .filter(|word| !word.is_empty() && *word != "qw")
        .skip_while(|word| *word != "FATAL");
    words.next().is_some() && words.next() == Some("all")
}

fn is_word(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn finding(file: &str, line: usize, column: usize, rule: &str, message: &str) -> FileFinding {
    let one_based = |index: usize| u64::try_from(index).unwrap_or(u64::MAX - 1) + 1;
    FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule.to_owned(),
            message: message.to_owned(),
            severity: ToolSeverity::Error,
            start: TextPosition {
                column: one_based(column),
                line: one_based(line),
            },
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Utf8,
            related: Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(source: &str) -> Vec<(String, u64, u64)> {
        perl_guard("a.pl", source)
            .into_iter()
            .map(|entry| {
                assert_eq!(entry.finding.severity, ToolSeverity::Error);
                assert_eq!(entry.finding.encoding, ColumnEncoding::Utf8);
                (
                    entry.finding.rule_id,
                    entry.finding.start.line,
                    entry.finding.start.column,
                )
            })
            .collect()
    }

    fn one(rule: &str, line: u64, column: u64) -> Vec<(String, u64, u64)> {
        vec![(rule.to_owned(), line, column)]
    }

    #[test]
    fn warnings_must_be_fatal() {
        for (source, want) in [
            ("use strict;\nuse warnings;\n", Some((2, 1))),
            ("use strict; use warnings;\n", Some((1, 13))),
            ("{\n    use warnings qw(void);\n}\n", Some((2, 5))),
            ("use warnings FATAL => 'void';\n", Some((1, 1))),
            ("use warnings\n    'void';\n", Some((1, 1))),
            (
                "use warnings FATAL => 'all'; use warnings;\n",
                Some((1, 30)),
            ),
            ("use warnings FATAL => 'all';\n", None),
            ("use warnings FATAL => \"all\", NONFATAL => 'once';\n", None),
            ("use warnings qw(FATAL all);\n", None),
            ("use warnings\n    FATAL => 'all';\n", None),
            ("my $n = $#list; use warnings;\n", Some((1, 17))),
            ("use warnings;\r\n", Some((1, 1))),
            ("print 'use warnings';\n", None),
            ("1; # use warnings;\n", None),
            ("use warnings FATAL => 'all'\r\n;\r\n", None),
            ("use warnings::register;\n", None),
            ("no warnings 'once';\n", None),
        ] {
            let want = want.map_or_else(Vec::new, |(line, column)| {
                one(WARNINGS_NOT_FATAL, line, column)
            });
            assert_eq!(rules(source), want, "{source}");
        }
    }

    #[test]
    fn a_no_critic_needs_a_reason() {
        for (source, want) in [
            ("no strict 'refs';    ## no critic (NoStrict)\n", Some(22)),
            ("## no critic qw(NoStrict, Foo::Bar) #\n", Some(1)),
            ("##no critic 'NoStrict'\n", Some(1)),
            ("## no critic (NoStrict) # symbol table lookup\n", None),
            ("## no critic qw(NoStrict): symbol table lookup\n", None),
            ("## no critic\n", None),
            ("# no critic (NoStrict)\n", None),
            ("## use critic\n", None),
        ] {
            let want = want.map_or_else(Vec::new, |column| one(REASONLESS_NO_CRITIC, 1, column));
            assert_eq!(rules(source), want, "{source}");
        }
    }

    #[test]
    fn text_that_is_not_code_is_skipped() {
        for source in [
            "=pod\n\n    use warnings;\n\n=cut\n",
            "print <<\"END\";\nuse warnings;\nEND\n",
            "print <<~END;\n    use warnings;\n    END\n",
            "1;\n__END__\nuse warnings;\n",
        ] {
            assert_eq!(rules(source), [], "{source}");
        }
        for source in [
            "=pod\n\n=cut\nuse warnings;\n",
            "print <<A, <<'B';\nA\nB\nuse warnings;\n",
            "my $x = 1 <<2;\n\n\nuse warnings;\n",
        ] {
            assert_eq!(rules(source), one(WARNINGS_NOT_FATAL, 4, 1), "{source}");
        }
    }
}
