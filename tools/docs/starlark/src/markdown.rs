use core::iter;

const ABBREVIATIONS: [&str; 4] = ["e.g", "i.e", "etc", "vs"];

pub(crate) fn code(text: &str) -> String {
    let longest = text
        .split(|ch| ch != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest.saturating_add(1));
    if text.starts_with('`') || text.ends_with('`') {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

pub(crate) fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

pub(crate) fn inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if first == '`' {
            let (span, tail) = code_span(rest);
            out.push_str(span);
            rest = tail;
            continue;
        }
        if let Some((label, target, tail)) = link(rest) {
            if target.starts_with("https://") || target.starts_with("http://") {
                out.push('[');
                out.push_str(&inline(label));
                out.push_str("](");
                out.push_str(target);
                out.push(')');
            } else {
                out.push_str(&inline(label));
            }
            rest = tail;
            continue;
        }
        if first == '<' {
            out.push('\\');
        }
        out.push(first);
        rest = rest.strip_prefix(first).unwrap_or_default();
    }
    out
}

fn code_span(text: &str) -> (&str, &str) {
    let ticks = text.bytes().take_while(|byte| *byte == b'`').count();
    let (marker, after) = text.split_at_checked(ticks).unwrap_or((text, ""));
    let end = after
        .find(marker)
        .map_or(ticks, |found| ticks.saturating_mul(2).saturating_add(found));
    text.split_at_checked(end).unwrap_or((text, ""))
}

fn link(text: &str) -> Option<(&str, &str, &str)> {
    let (label, after) = text.strip_prefix('[')?.split_once("](")?;
    let (target, tail) = after.split_once(')')?;
    (!label.contains(['[', ']'])).then_some((label, target, tail))
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

fn opens_block(line: &str) -> bool {
    let line = line.trim_start();
    is_fence(line)
        || ["- ", "* ", "#"]
            .iter()
            .any(|marker| line.starts_with(marker))
}

pub(crate) fn lead(doc: &str) -> (String, String) {
    let doc = doc.trim();
    let mut taken = 0usize;
    let mut words: Vec<&str> = Vec::new();
    for line in doc.lines() {
        if line.trim().is_empty() || opens_block(line) {
            break;
        }
        words.push(line.trim());
        taken = taken.saturating_add(1);
    }
    let rest: Vec<&str> = doc.lines().skip(taken).collect();
    (
        inline(&words.join(" ")),
        body(rest.join("\n").trim_matches('\n')),
    )
}

pub(crate) fn body(doc: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut prose: Vec<&str> = Vec::new();
    let mut fenced = false;
    for line in doc.lines() {
        let fence = is_fence(line);
        if fenced || fence {
            if !prose.is_empty() {
                out.push(inline(&prose.join("\n")));
                prose.clear();
            }
            out.push(line.to_owned());
            fenced ^= fence;
        } else {
            prose.push(line);
        }
    }
    if !prose.is_empty() {
        out.push(inline(&prose.join("\n")));
    }
    out.join("\n")
}

pub(crate) fn first_sentence(paragraph: &str) -> &str {
    let mut in_code = false;
    let ends = paragraph
        .char_indices()
        .zip(paragraph.chars().skip(1).chain(iter::once(' ')));
    for ((index, ch), next) in ends {
        if ch == '`' {
            in_code = !in_code;
        }
        if in_code || ch != '.' || next != ' ' {
            continue;
        }
        let (before, _) = paragraph
            .split_at_checked(index)
            .unwrap_or((paragraph, ""));
        if !ABBREVIATIONS.iter().any(|word| before.ends_with(word)) {
            return paragraph
                .get(..=index)
                .unwrap_or(paragraph);
        }
    }
    paragraph
}

pub(crate) fn link_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\\' | '[' | ']' | '<' | '>' | '`' | '_' | '*') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}
