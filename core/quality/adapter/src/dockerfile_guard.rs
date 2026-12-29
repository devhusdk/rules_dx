use quality_finding::common::{FileFinding, finding};
use std::collections::{BTreeMap, BTreeSet};

use crate::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "hadolint";

pub const REASONLESS_IGNORE: &str = "guard/reasonless_ignore";
pub const UNPINNED_IMAGE: &str = "guard/unpinned_image";
pub const TLS_OFF: &str = "guard/tls_off";

const DIGEST: &str = "@sha256:";

struct Instruction {
    line: u64,
    text: String,
}

#[must_use]
pub fn dockerfile_guard(file: &str, source: &str) -> Vec<FileFinding> {
    let mut findings = Vec::new();
    let (instructions, ignores) = split(source);
    for (line, column) in ignores {
        findings.push(guard_finding(
            file,
            line,
            column,
            REASONLESS_IGNORE,
            "a hadolint ignore needs a reason: add `# <why>` after the rule list".to_owned(),
        ));
    }
    let mut args = BTreeMap::new();
    let mut stages = BTreeSet::new();
    let mut seen_from = false;
    for instruction in &instructions {
        let mut words = instruction.text.split_whitespace();
        let Some(keyword) = words.next() else {
            continue;
        };
        let rest: Vec<&str> = words.collect();
        match keyword.to_ascii_uppercase().as_str() {
            "ARG" if !seen_from => {
                for arg in &rest {
                    if let Some((name, value)) = arg.split_once('=') {
                        drop(args.insert(name.to_owned(), unquote(value).to_owned()));
                    }
                }
            }
            "FROM" => {
                seen_from = true;
                let mut operands = rest.iter().filter(|word| !word.starts_with("--"));
                let Some(image) = operands.next() else {
                    continue;
                };
                if !pinned(image, &args, &stages) {
                    findings.push(guard_finding(
                        file,
                        instruction.line,
                        1,
                        UNPINNED_IMAGE,
                        format!(
                            "`FROM {image}` has no `{DIGEST}` digest; pin the base image by digest"
                        ),
                    ));
                }
                if let (Some(word), Some(alias)) = (operands.next(), operands.next())
                    && word.eq_ignore_ascii_case("as")
                {
                    let _: bool = stages.insert(alias.to_ascii_lowercase());
                }
            }
            "RUN" => {
                if let Some(flag) = tls_off(&instruction.text) {
                    findings.push(guard_finding(
                        file,
                        instruction.line,
                        1,
                        TLS_OFF,
                        format!("`{flag}` turns off TLS verification; fix the certificate instead"),
                    ));
                }
            }
            _ => {}
        }
    }
    findings
}

fn split(source: &str) -> (Vec<Instruction>, Vec<(u64, u64)>) {
    let escape = escape_char(source);
    let mut instructions: Vec<Instruction> = Vec::new();
    let mut ignores = Vec::new();
    let mut current: Option<Instruction> = None;
    let mut heredocs: Vec<String> = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    for (index, &raw) in lines.iter().enumerate() {
        let line = u64::try_from(index).unwrap_or(u64::MAX - 1) + 1;
        let trimmed = raw.trim_start();
        if let Some(end) = heredocs.first() {
            if trimmed.trim_end() == end {
                drop(heredocs.remove(0));
            }
            if let Some(last) = instructions.last_mut() {
                last.text.push('\n');
                last.text.push_str(raw);
            }
            continue;
        }
        if let Some(comment) = trimmed.strip_prefix('#') {
            if reasonless_ignore(comment) {
                let column = u64::try_from(raw.len() - trimmed.len()).unwrap_or(u64::MAX - 1) + 1;
                ignores.push((line, column));
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        let body = raw.trim_end();
        let (body, continues) = match body.strip_suffix(escape) {
            Some(head) => (head, true),
            None => (body, false),
        };
        let instruction = current.get_or_insert_with(|| Instruction {
            line,
            text: String::new(),
        });
        push_text(instruction, body);
        if !continues && let Some(done) = current.take() {
            heredocs = heredoc_ends(&done.text);
            if !all_end(&heredocs, lines.get(index + 1..).unwrap_or_default()) {
                heredocs.clear();
            }
            instructions.push(done);
        }
    }
    instructions.extend(current);
    (instructions, ignores)
}

fn push_text(instruction: &mut Instruction, text: &str) {
    if !instruction.text.is_empty() {
        instruction.text.push(' ');
    }
    instruction.text.push_str(text);
}

fn escape_char(source: &str) -> char {
    for line in source.lines() {
        let Some(directive) = line.trim().strip_prefix('#') else {
            break;
        };
        let Some((key, value)) = directive.split_once('=') else {
            break;
        };
        if key.trim().eq_ignore_ascii_case("escape") {
            return value.trim().chars().next().unwrap_or('\\');
        }
    }
    '\\'
}

fn heredoc_ends(text: &str) -> Vec<String> {
    let mut words = shell_words(text).into_iter();
    let mut keyword = words.next().unwrap_or_default();
    if keyword.eq_ignore_ascii_case("ONBUILD") {
        keyword = words.next().unwrap_or_default();
    }
    if !["RUN", "COPY", "ADD"]
        .iter()
        .any(|each| keyword.eq_ignore_ascii_case(each))
    {
        return Vec::new();
    }
    let mut arithmetic = false;
    words
        .filter_map(|word| {
            let inside = arithmetic || word.contains("$((");
            arithmetic = inside && !word.contains("))");
            if inside {
                return None;
            }
            let tail = word
                .trim_start_matches(|ch: char| ch.is_ascii_digit())
                .strip_prefix("<<")?;
            let end: String = tail
                .strip_prefix('-')
                .unwrap_or(tail)
                .trim_start_matches(['"', '\''])
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .collect();
            (!end.is_empty()).then_some(end)
        })
        .collect()
}

fn shell_words(text: &str) -> Vec<&str> {
    let mut quote = None;
    let mut escaped = false;
    text.split(|ch: char| {
        if escaped {
            escaped = false;
            return false;
        }
        match quote {
            Some(open) if ch == open => quote = None,
            _ if ch == '\\' && quote != Some('\'') => escaped = true,
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None => return ch.is_whitespace(),
            Some(_) => {}
        }
        false
    })
    .filter(|word| !word.is_empty())
    .collect()
}

fn all_end(ends: &[String], mut lines: &[&str]) -> bool {
    ends.iter().all(|end| {
        let Some(at) = lines.iter().position(|line| line.trim() == end) else {
            return false;
        };
        lines = lines.get(at + 1..).unwrap_or_default();
        true
    })
}

fn reasonless_ignore(comment: &str) -> bool {
    let Some(rest) = comment.trim_start().strip_prefix("hadolint") else {
        return false;
    };
    let rest = rest.trim_start();
    let rest = rest.strip_prefix("global").map_or(rest, str::trim_start);
    let Some(rules) = rest.strip_prefix("ignore=") else {
        return false;
    };
    let after = rules.trim_start_matches(|ch: char| !ch.is_whitespace() && ch != '#');
    after
        .trim_start()
        .strip_prefix('#')
        .is_none_or(|reason| reason.trim().is_empty())
}

fn pinned(image: &str, args: &BTreeMap<String, String>, stages: &BTreeSet<String>) -> bool {
    let image = expand(image, args);
    let lower = image.to_ascii_lowercase();
    lower == "scratch"
        || stages.contains(&lower)
        || (!image.contains('$') && image.contains(DIGEST))
}

fn expand(word: &str, args: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = word;
    while let Some((head, tail)) = rest.split_once('$') {
        out.push_str(head);
        let (name, fallback, after) = if let Some((body, after)) = tail
            .strip_prefix('{')
            .and_then(|inner| inner.split_once('}'))
        {
            let (name, fallback) = body
                .split_once(":-")
                .map_or((body, None), |(name, value)| (name, Some(value)));
            (name, fallback, after)
        } else {
            let after = tail.trim_start_matches(|ch: char| ch.is_ascii_alphanumeric() || ch == '_');
            let name = tail.strip_suffix(after).unwrap_or(tail);
            (name, None, after)
        };
        match args.get(name).map(String::as_str).or(fallback) {
            Some(value) if !value.is_empty() => out.push_str(value),
            _ => {
                out.push('$');
                out.push_str(tail.strip_suffix(after).unwrap_or(tail));
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn unquote(value: &str) -> &str {
    value.trim_matches(['"', '\''])
}

const CURL_VALUE_FLAGS: &str = "AbcCdDeEFhHKmoPQrtTuUwxXyYz";

fn tls_off(script: &str) -> Option<String> {
    let mut command: Option<(&str, bool)> = None;
    let mut continued = false;
    for line in script.lines() {
        if !continued {
            command = None;
        }
        let line = line.trim_end();
        continued = line.ends_with('\\');
        for raw in line.split_whitespace() {
            let word = raw.trim_matches(['"', '\'', '[', ']', ',']);
            let ends_command = word.ends_with(';');
            let word = word.trim_end_matches(';').trim_end_matches(['"', '\'']);
            if matches!(word, "&&" | "||" | "|" | "") {
                command = None;
                continue;
            }
            let (opened, substituted) = opened_command(word);
            let name = opened.rsplit('/').next().unwrap_or(opened);
            let name = name.trim_end_matches([')', '`']);
            let closes = opened.ends_with([')', '`']);
            if name == "curl" || name == "wget" {
                command = Some((name, substituted));
            } else if let Some((tool, _)) = command {
                let flag = word.trim_end_matches([')', '`', '"', '\'']);
                let insecure = if tool == "curl" {
                    flag == "--insecure" || short_flag(flag, 'k')
                } else {
                    flag == "--no-check-certificate"
                };
                if insecure {
                    return Some(format!("{tool} {flag}"));
                }
            }
            if ends_command || (closes && command.is_some_and(|(_, inside)| inside)) {
                command = None;
            }
        }
    }
    None
}

fn opened_command(word: &str) -> (&str, bool) {
    let assigned = word
        .split_once('=')
        .filter(|(name, _)| {
            name.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        })
        .map_or(word, |(_, value)| value);
    let value = assigned.trim_start_matches(['"', '\'']);
    let opened = value.trim_start_matches(['$', '(', '`']);
    (opened, opened.len() < value.len())
}

fn short_flag(word: &str, wanted: char) -> bool {
    let Some(group) = word.strip_prefix('-').filter(|rest| !rest.starts_with('-')) else {
        return false;
    };
    for flag in group.chars() {
        if flag == wanted {
            return true;
        }
        if CURL_VALUE_FLAGS.contains(flag) {
            return false;
        }
    }
    false
}

fn guard_finding(file: &str, line: u64, column: u64, rule: &str, message: String) -> FileFinding {
    finding(
        TOOL,
        file,
        rule.to_owned(),
        message,
        ToolSeverity::Error,
        TextPosition { column, line },
        ColumnEncoding::Utf8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pinned_image() -> String {
        format!("busybox:1.36@sha256:{}", "0".repeat(64))
    }

    fn rules(source: &str) -> Vec<(String, u64)> {
        dockerfile_guard("Dockerfile", source)
            .into_iter()
            .map(|entry| {
                assert_eq!(entry.finding.severity, ToolSeverity::Error);
                assert_eq!(entry.finding.encoding, ColumnEncoding::Utf8);
                (entry.finding.rule_id, entry.finding.start.line)
            })
            .collect()
    }

    fn one(rule: &str, line: u64) -> Vec<(String, u64)> {
        vec![(rule.to_owned(), line)]
    }

    #[test]
    fn clean_source_has_no_findings() {
        let pinned = pinned_image();
        let source = format!(
            "# hadolint ignore=DL3018 # apk pins drift weekly\n\
             FROM {pinned} AS build\n\
             RUN apk add curl && curl -fsSL https://example.com/a -o /a\n\
             FROM build\n\
             FROM scratch\n\
             COPY --from=build /a /a\n"
        );
        assert_eq!(rules(&source), []);
    }

    #[test]
    fn an_ignore_needs_a_reason() {
        let pinned = pinned_image();
        assert_eq!(
            rules(&format!("# hadolint ignore=DL3007\nFROM {pinned}\n")),
            one(REASONLESS_IGNORE, 1)
        );
        assert_eq!(
            rules(&format!(
                "FROM {pinned}\n  # hadolint global ignore=DL3007,DL3008 #\n"
            )),
            one(REASONLESS_IGNORE, 2)
        );
        assert_eq!(
            rules(&format!(
                "# hadolint global ignore=DL3007 # base moves with releases\nFROM {pinned}\n"
            )),
            []
        );
        assert_eq!(
            rules(&format!("# hadolint shell=bash\nFROM {pinned}\n")),
            []
        );
    }

    #[test]
    fn a_base_image_needs_a_digest() {
        assert_eq!(rules("FROM busybox:1.36\n"), one(UNPINNED_IMAGE, 1));
        assert_eq!(
            rules("FROM --platform=linux/amd64 busybox:latest AS base\n"),
            one(UNPINNED_IMAGE, 1)
        );
        assert_eq!(rules("from \\\n  busybox\n"), one(UNPINNED_IMAGE, 1));
    }

    #[test]
    fn global_args_expand_in_from() {
        let pinned = pinned_image();
        assert_eq!(rules(&format!("ARG BASE={pinned}\nFROM ${{BASE}}\n")), []);
        assert_eq!(rules(&format!("FROM ${{BASE:-{pinned}}}\n")), []);
        assert_eq!(
            rules("ARG BASE=busybox\nFROM $BASE\n"),
            one(UNPINNED_IMAGE, 2)
        );
        assert_eq!(rules("ARG BASE\nFROM ${BASE}\n"), one(UNPINNED_IMAGE, 2));
        let digest = format!("@sha256:{}", "0".repeat(64));
        assert_eq!(
            rules(&format!(
                "ARG NAME_1=busybox\nFROM r.io/$NAME_1:1{digest}\n"
            )),
            []
        );
        assert_eq!(
            rules(&format!("FROM r.io/${{NAME}}{digest}\n")),
            one(UNPINNED_IMAGE, 1)
        );
        assert_eq!(
            rules("FROM busybox AS base\nARG IMAGE=base\nFROM $IMAGE\n"),
            [one(UNPINNED_IMAGE, 1), one(UNPINNED_IMAGE, 3)].concat()
        );
    }

    #[test]
    fn insecure_downloads_fail() {
        let pinned = pinned_image();
        let run = |cmd: &str| rules(&format!("FROM {pinned}\nRUN {cmd}\n"));
        assert_eq!(run("curl -k https://x"), one(TLS_OFF, 2));
        assert_eq!(
            run("apk add curl && curl -fsSLk https://x"),
            one(TLS_OFF, 2)
        );
        assert_eq!(run("/opt/tools/curl --insecure https://x"), one(TLS_OFF, 2));
        assert_eq!(
            run("wget --no-check-certificate https://x"),
            one(TLS_OFF, 2)
        );
        assert_eq!(run("[\"curl\", \"-k\", \"https://x\"]"), one(TLS_OFF, 2));
        assert_eq!(
            rules(&format!(
                "FROM {pinned}\nRUN set -e; \\\n    curl \\\n    -k https://x\n"
            )),
            one(TLS_OFF, 2)
        );
        assert_eq!(run("curl -fsSL https://x; ls -k"), []);
        assert_eq!(run("tar -xkf a.tar"), []);
        assert_eq!(run("curl -fsSL https://x | tar -xkf -"), []);
        assert_eq!(run("curl -fsSL https://kernel.org/k"), []);
        assert_eq!(run("curl --keepalive-time 2 https://x"), []);
        assert_eq!(run("wget -k https://x"), []);
    }

    #[test]
    fn heredoc_bodies_are_not_instructions() {
        let pinned = pinned_image();
        let source =
            format!("FROM {pinned}\nRUN <<EOF\nFROM busybox\ncurl -k https://x\nEOF\nRUN true\n");
        assert_eq!(rules(&source), one(TLS_OFF, 2));
        let two = format!(
            "FROM {pinned}\r\nCOPY <<A <<-'B' /d/\r\nFROM a\r\nA\r\nFROM b\r\n\tB\r\nFROM busybox\r\n"
        );
        assert_eq!(rules(&two), one(UNPINNED_IMAGE, 7));
    }

    #[test]
    fn only_a_shell_word_of_run_copy_or_add_opens_a_heredoc() {
        let pinned = pinned_image();
        for line in [
            "RUN export N=$((1<<20)) && make",
            "RUN export N=$(( 1 <<20 )) && make",
            "RUN echo \"use <<EOF here\"",
            "RUN echo 'x <<EOF'",
            "RUN cat <<<word",
            "LABEL usage=see <<EOF",
            "ENV A=1 <<EOF",
            "RUN cat <<MISSING",
        ] {
            let source = format!("FROM {pinned}\n{line}\nFROM busybox\nRUN curl -k https://x\n");
            assert_eq!(
                rules(&source),
                [one(UNPINNED_IMAGE, 3), one(TLS_OFF, 4)].concat(),
                "{line}"
            );
        }
    }

    #[test]
    fn tls_is_off_only_for_a_real_curl_flag() {
        let pinned = pinned_image();
        let run = |cmd: &str| rules(&format!("FROM {pinned}\nRUN {cmd}\n"));
        for clean in [
            "curl -sSLo/usr/local/bin/kubectl https://x",
            "<<EOF\ncurl -o a.txt https://x\nsort -k2 a.txt\nEOF",
            "echo $(curl https://x) -k",
            "(curl https://x) && ls -k",
        ] {
            assert_eq!(run(clean), [], "{clean}");
        }
        for off in [
            "V=$(curl -k https://x)",
            "V=\"$(curl -k https://x)\"",
            "(curl -k https://x)",
            "echo `curl -k https://x`",
            "echo $(curl --insecure)",
            "<<EOF\ncurl \\\n  -k https://x\nEOF",
        ] {
            assert_eq!(run(off), one(TLS_OFF, 2), "{off}");
        }
    }

    #[test]
    fn a_comment_or_blank_line_does_not_end_an_instruction() {
        let pinned = pinned_image();
        let source =
            format!("FROM {pinned}\nRUN curl \\\n  # the mirror\n\n  -k https://x\nFROM busybox\n");
        assert_eq!(
            rules(&source),
            [one(TLS_OFF, 2), one(UNPINNED_IMAGE, 6)].concat()
        );
    }

    #[test]
    fn the_escape_directive_changes_the_continuation() {
        let pinned = pinned_image();
        let source = format!("# escape=`\nFROM {pinned}\nRUN curl `\n  -k https://x\n");
        assert_eq!(rules(&source), one(TLS_OFF, 3));
    }
}
