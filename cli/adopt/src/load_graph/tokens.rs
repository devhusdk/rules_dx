pub(super) const MULTI_CHAR_OPS: [&str; 19] = [
    "//=", ">>=", "<<=", "**=", "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "|=", "&=",
    "^=", "//", "**", "->",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tok<'src> {
    Newline,
    Op(&'src str),
    Str,
    Word(&'src str, bool),
}

pub(super) struct Span {
    pub(super) body_len: usize,
    pub(super) start: usize,
    pub(super) width: usize,
}

impl Span {
    pub(super) const fn body_start(&self) -> usize {
        self.start.saturating_add(self.width)
    }

    pub(super) const fn end(&self) -> usize {
        self.body_start()
            .saturating_add(self.body_len)
            .saturating_add(self.width)
    }
}

pub(super) fn depth_after(depth: u32, tok: Tok<'_>) -> u32 {
    match tok {
        Tok::Op("(" | "[" | "{") => depth.saturating_add(1),
        Tok::Op(")" | "]" | "}") => depth.saturating_sub(1),
        Tok::Newline | Tok::Op(_) | Tok::Str | Tok::Word(..) => depth,
    }
}

pub(super) fn next_token<'src>(
    source: &'src str,
    pos: usize,
    spans: &[Span],
) -> (Option<Tok<'src>>, usize) {
    let rest = source.get(pos..).unwrap_or_default();
    let Some(ch) = rest.chars().next() else {
        return (None, source.len());
    };
    let after = pos.saturating_add(ch.len_utf8());
    if ch == '"' || ch == '\'' {
        return spans
            .iter()
            .find(|span| span.start == pos)
            .map_or((None, after), |span| (Some(Tok::Str), span.end()));
    }
    if ch == '\\' && rest.starts_with("\\\n") {
        return (None, pos.saturating_add(2));
    }
    if ch == '#' {
        return (
            None,
            pos.saturating_add(rest.find('\n').unwrap_or(rest.len())),
        );
    }
    if ch == '\n' {
        return (Some(Tok::Newline), after);
    }
    if ch.is_whitespace() {
        return (None, after);
    }
    let word = ch.is_alphanumeric() || ch == '_';
    let len = if word {
        rest.find(|each: char| !(each.is_alphanumeric() || each == '_'))
            .unwrap_or(rest.len())
    } else {
        MULTI_CHAR_OPS
            .iter()
            .find(|op| rest.starts_with(**op))
            .map_or_else(|| ch.len_utf8(), |op| op.len())
    };
    let text = rest.get(..len).unwrap_or_default();
    let tok = if word {
        let at_line_start = source
            .get(..pos)
            .is_none_or(|before| before.is_empty() || before.ends_with('\n'));
        Tok::Word(text, at_line_start)
    } else {
        Tok::Op(text)
    };
    (Some(tok), pos.saturating_add(len))
}

pub(super) fn string_literals(source: &str) -> Vec<&str> {
    string_spans(source)
        .iter()
        .filter_map(|span| {
            source.get(span.body_start()..span.body_start().saturating_add(span.body_len))
        })
        .collect()
}

pub(super) fn string_spans(source: &str) -> Vec<Span> {
    let mut found = Vec::new();
    let mut pos = 0;
    while let Some(rest) = source.get(pos..) {
        let Some(offset) = rest.find(['#', '"', '\'']) else {
            break;
        };
        let at = pos.saturating_add(offset);
        let tail = source.get(at..).unwrap_or_default();
        let Some(opener) = tail.chars().next() else {
            break;
        };
        if opener == '#' {
            pos = at.saturating_add(tail.find('\n').unwrap_or(tail.len()));
            continue;
        }
        let triple = tail.starts_with(&opener.to_string().repeat(3));
        let width = if triple { 3 } else { 1 };
        let quote = tail.get(..width).unwrap_or_default();
        let body_start = at.saturating_add(width);
        let body = source.get(body_start..).unwrap_or_default();
        let mut escaped = false;
        let mut closing = None;
        for (index, each) in body.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if each == '\\' {
                escaped = true;
                continue;
            }
            if each == '\n' && !triple {
                break;
            }
            if body
                .get(index..)
                .is_some_and(|text| text.starts_with(quote))
            {
                closing = Some(index);
                break;
            }
        }
        let Some(end) = closing else {
            pos = body_start;
            continue;
        };
        found.push(Span {
            start: at,
            width,
            body_len: end,
        });
        pos = body_start.saturating_add(end).saturating_add(width);
    }
    found
}

pub(super) fn tokens(source: &str) -> Vec<Tok<'_>> {
    let spans = string_spans(source);
    let mut toks = Vec::new();
    let mut depth = 0u32;
    let mut pos = 0;
    while pos < source.len() {
        let (tok, next) = next_token(source, pos, &spans);
        if let Some(each) = tok {
            depth = depth_after(depth, each);
            if each != Tok::Newline || depth == 0 {
                toks.push(each);
            }
        }
        pos = next;
    }
    toks
}
