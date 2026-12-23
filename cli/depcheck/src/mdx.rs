const TAB_WIDTH: usize = 4;

enum Container {
    Item(usize),
    Quote,
}

struct Fence {
    closer_indent: usize,
    marker: char,
    width: usize,
}

pub(crate) fn without_fenced_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut containers = Vec::new();
    let mut open: Option<Fence> = None;
    for line in text.split_inclusive('\n') {
        let expanded = expand_tabs(line.trim_end());
        let (depth, mut rest) = enter_containers(&containers, &expanded);
        if depth < containers.len() {
            containers.truncate(depth);
            open = None;
        }
        if let Some(fence) = &open {
            if closes(fence, rest) {
                open = None;
            }
            out.push('\n');
            continue;
        }
        while let Some((container, inner)) = opened_container(rest) {
            containers.push(container);
            rest = inner;
        }
        open = opened_fence(rest);
        out.push_str(if open.is_some() { "\n" } else { line });
    }
    out
}

fn expand_tabs(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut column = 0;
    for ch in line.chars() {
        let width = if ch == '\t' {
            TAB_WIDTH - column % TAB_WIDTH
        } else {
            1
        };
        if ch == '\t' {
            out.extend(core::iter::repeat_n(' ', width));
        } else {
            out.push(ch);
        }
        column += width;
    }
    out
}

fn split_indent(text: &str) -> (usize, &str) {
    let body = text.trim_start_matches(' ');
    (text.len() - body.len(), body)
}

fn enter_containers<'line>(containers: &[Container], line: &'line str) -> (usize, &'line str) {
    let mut rest = line;
    for (depth, container) in containers.iter().enumerate() {
        let inner = match container {
            Container::Item(_) if rest.is_empty() => Some(rest),
            Container::Item(width) => rest
                .split_at_checked(*width)
                .filter(|(indent, _)| indent.trim_start_matches(' ').is_empty())
                .map(|(_, inner)| inner),
            Container::Quote => quoted(rest),
        };
        let Some(inner) = inner else {
            return (depth, rest);
        };
        rest = inner;
    }
    (containers.len(), rest)
}

fn quoted(text: &str) -> Option<&str> {
    let inner = split_indent(text).1.strip_prefix('>')?;
    Some(inner.strip_prefix(' ').unwrap_or(inner))
}

fn opened_container(text: &str) -> Option<(Container, &str)> {
    if let Some(inner) = quoted(text) {
        return Some((Container::Quote, inner));
    }
    let (indent, body) = split_indent(text);
    let digits = body.trim_start_matches(|ch: char| ch.is_ascii_digit());
    let after = if digits.len() == body.len() {
        body.strip_prefix(['-', '*', '+'])
    } else {
        digits.strip_prefix(['.', ')'])
    }?;
    let marker = indent + body.len() - after.len();
    let (padding, content) = split_indent(after);
    if content.is_empty() {
        return Some((Container::Item(marker + 1), content));
    }
    (padding > 0).then_some((Container::Item(marker + padding), content))
}

fn opened_fence(text: &str) -> Option<Fence> {
    let (indent, body) = split_indent(text);
    let marker = body.chars().next().filter(|ch| matches!(ch, '`' | '~'))?;
    let info = body.trim_start_matches(marker);
    let width = body.len() - info.len();
    (width >= 3 && !(marker == '`' && info.contains('`'))).then_some(Fence {
        closer_indent: indent.max(TAB_WIDTH - 1),
        marker,
        width,
    })
}

fn closes(fence: &Fence, text: &str) -> bool {
    let (indent, body) = split_indent(text);
    indent <= fence.closer_indent
        && body.len() >= fence.width
        && body.trim_start_matches(fence.marker).is_empty()
}
