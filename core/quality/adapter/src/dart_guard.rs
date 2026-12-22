use quality_finding::common::FileFinding;

use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "dart";

pub const IGNORE_FOR_FILE: &str = "guard/ignore_for_file";
pub const IGNORE_TYPE: &str = "guard/ignore_type";

const QUOTES: &[&str] = &["'''", "\"\"\"", "'", "\""];

#[must_use]
pub fn dart_guard(file: &str, source: &str) -> Vec<FileFinding> {
    let mut findings = Vec::new();
    let mut rest = source;
    while let Some(ch) = rest.chars().next() {
        let len = if rest.starts_with("//") {
            let comment = rest.lines().next().unwrap_or(rest);
            if let Some((rule, message)) = blanket_ignore(comment) {
                let before = source.strip_suffix(rest).unwrap_or_default();
                findings.push(finding(file, before, rule, message));
            }
            comment.len()
        } else if rest.starts_with("/*") {
            block_comment_len(rest)
        } else {
            string_len(rest).unwrap_or_else(|| ch.len_utf8())
        };
        rest = rest.split_at(len).1;
    }
    findings
}

fn blanket_ignore(comment: &str) -> Option<(&'static str, &'static str)> {
    let text = comment.strip_prefix("//")?;
    if text.trim_start_matches(' ').starts_with("ignore_for_file:") {
        return Some((
            IGNORE_FOR_FILE,
            "`ignore_for_file` hides a diagnostic in the whole file: put `// ignore: <code>` on the line it applies to",
        ));
    }
    let codes = text
        .trim_start_matches('/')
        .trim_start_matches(' ')
        .strip_prefix("ignore:")?;
    ignores_a_type(codes).then_some((
        IGNORE_TYPE,
        "`// ignore: type=` hides every diagnostic of that type: name the diagnostic codes",
    ))
}

fn ignores_a_type(codes: &str) -> bool {
    codes
        .split(',')
        .map(str::trim)
        .find(|code| {
            !code
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '/'))
        })
        .and_then(|code| code.split_once('='))
        .is_some_and(|(name, kind)| {
            name.trim_end().eq_ignore_ascii_case("type")
                && kind
                    .trim_start()
                    .starts_with(|ch: char| ch.is_ascii_alphabetic())
        })
}

fn block_comment_len(text: &str) -> usize {
    let mut depth = 0u32;
    let mut rest = text;
    while let Some(ch) = rest.chars().next() {
        let len = if rest.starts_with("/*") {
            depth = depth.saturating_add(1);
            2
        } else if rest.starts_with("*/") {
            depth = depth.saturating_sub(1);
            2
        } else {
            ch.len_utf8()
        };
        rest = rest.split_at(len).1;
        if depth == 0 {
            break;
        }
    }
    text.len() - rest.len()
}

fn string_len(text: &str) -> Option<usize> {
    let (raw, body) = text
        .strip_prefix('r')
        .map_or((false, text), |body| (true, body));
    let quote = QUOTES
        .iter()
        .copied()
        .find(|quote| body.starts_with(quote))?;
    let mut rest = body.strip_prefix(quote)?;
    loop {
        if let Some(after) = rest.strip_prefix(quote) {
            return Some(text.len() - after.len());
        }
        let width = match rest.chars().next() {
            None => return Some(text.len()),
            Some('\n') if quote.len() == 1 => return Some(text.len() - rest.len()),
            Some('\\') if !raw => 2,
            Some(_) => 1,
        };
        rest = rest
            .char_indices()
            .nth(width)
            .map_or("", |(at, _)| rest.split_at(at).1);
    }
}

fn finding(file: &str, before: &str, rule: &str, message: &str) -> FileFinding {
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let one_based = |index: usize| u64::try_from(index).unwrap_or(u64::MAX - 1) + 1;
    FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule.to_owned(),
            message: message.to_owned(),
            severity: ToolSeverity::Error,
            start: TextPosition {
                column: one_based(before.len() - line_start),
                line: one_based(before.matches('\n').count()),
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
        dart_guard("a.dart", source)
            .into_iter()
            .map(|entry| {
                (
                    entry.finding.rule_id,
                    entry.finding.start.line,
                    entry.finding.start.column,
                )
            })
            .collect()
    }

    #[test]
    fn an_ignore_must_name_codes_on_one_line() {
        for (source, want) in [
            (
                "// ignore_for_file: avoid_print\n",
                Some((IGNORE_FOR_FILE, 1, 1)),
            ),
            (
                "\r\n//ignore_for_file: type=lint\r\n",
                Some((IGNORE_FOR_FILE, 2, 1)),
            ),
            ("f(); // ignore: type=lint\n", Some((IGNORE_TYPE, 1, 6))),
            (
                "/// ignore: avoid_print, Type = warning, because\n",
                Some((IGNORE_TYPE, 1, 1)),
            ),
            ("f(); // ignore: avoid_print, plugin/code\n", None),
            ("f(); // ignore: avoid_print where type=lint\n", None),
            ("f(); // ignore: avoid_print, see a, type=lint\n", None),
            ("/// ignore_for_file: avoid_print\n", None),
            ("// never use ignore_for_file: here\n", None),
        ] {
            let want: Vec<_> = want
                .into_iter()
                .map(|(rule, line, column)| (rule.to_owned(), line, column))
                .collect();
            assert_eq!(rules(source), want, "{source}");
        }
    }

    #[test]
    fn only_line_comments_are_read() {
        let ignore = "// ignore_for_file: a\n";
        for hidden in [
            "/* /* */\n// ignore_for_file: b\n*/\n",
            "var s = '// ignore_for_file: b';\n\n\n",
            "var s = 'it\\'s // ignore_for_file: b';\n\n\n",
            "var s = '''\n'\n// ignore_for_file: b''';\n",
            "var s = \"${m[\"k\"]} // ignore_for_file: b\";\n\n\n",
            "var s = r'\\';\n\n\n",
            "var s = 'open\n\n\n",
        ] {
            assert_eq!(
                rules(&format!("{hidden}{ignore}")),
                [(IGNORE_FOR_FILE.to_owned(), 4, 1)],
                "{hidden}"
            );
        }
    }
}
