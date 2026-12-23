use crate::markdown::{code, code_span};

const TAGS: [&str; 12] = [
    "a", "b", "br", "code", "em", "i", "li", "ol", "p", "pre", "strong", "ul",
];

struct Tag<'text> {
    closes: bool,
    name: &'text str,
    tail: &'text str,
}

pub(crate) fn to_markdown(doc: &str) -> String {
    let mut out = String::with_capacity(doc.len());
    let mut rest = doc;
    let mut found = false;
    while let Some(first) = rest.chars().next() {
        if first == '`' {
            let (span, tail) = code_span(rest);
            out.push_str(span);
            rest = tail;
            continue;
        }
        let next = tag(rest);
        let Some(tag) = next else {
            out.push(first);
            rest = rest.strip_prefix(first).unwrap_or_default();
            continue;
        };
        found = true;
        rest = tag.tail;
        match tag.name {
            "code" if !tag.closes => {
                let (inner, tail) = rest.split_once("</code>").unwrap_or((rest, ""));
                let words: Vec<String> =
                    plain(inner).split_whitespace().map(str::to_owned).collect();
                out.push_str(&code(&words.join(" ")));
                rest = tail;
            }
            "pre" if !tag.closes => {
                let (inner, tail) = rest.split_once("</pre>").unwrap_or((rest, ""));
                out.push_str("\n\n```text\n");
                out.push_str(plain(inner).trim_matches('\n'));
                out.push_str("\n```\n\n");
                rest = tail;
            }
            "li" if !tag.closes => {
                out.push_str("\n- ");
                rest = rest.trim_start();
            }
            "p" | "ul" | "ol" => out.push_str("\n\n"),
            "br" => out.push('\n'),
            "b" | "strong" => out.push_str("**"),
            "i" | "em" => out.push('*'),
            _ => {}
        }
    }
    if found { tidy(&out) } else { doc.to_owned() }
}

fn tag(text: &str) -> Option<Tag<'_>> {
    let (inner, tail) = text.strip_prefix('<')?.split_once('>')?;
    let opened = inner.strip_prefix('/');
    let name = opened
        .unwrap_or(inner)
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .next()?;
    TAGS.contains(&name).then_some(Tag {
        closes: opened.is_some(),
        name,
        tail,
    })
}

fn plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(first) = rest.chars().next() {
        if let Some(tag) = tag(rest) {
            rest = tag.tail;
        } else {
            out.push(first);
            rest = rest.strip_prefix(first).unwrap_or_default();
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn tidy(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut fenced = false;
    for line in text.trim().lines() {
        let fence = line.trim_start().starts_with("```");
        let shown = if fenced || fence { line } else { line.trim() };
        fenced ^= fence;
        if fenced || !shown.is_empty() || lines.last().is_some_and(|last| !last.is_empty()) {
            lines.push(shown);
        }
    }
    lines.join("\n")
}
