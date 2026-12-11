use super::tokens::{Tok, depth_after, tokens};

pub(super) const READ_FOLLOWERS: [&str; 7] = [")", ",", "]", "}", "+", "==", "!="];

pub(super) fn assigns_name(segment: &[Tok<'_>], name: &str) -> bool {
    if matches!(segment, [Tok::Word(word, true), Tok::Op("="), Tok::Str] if *word == name) {
        return false;
    }
    let mut depth = 0u32;
    let mut last = None;
    for (index, tok) in segment.iter().copied().enumerate() {
        if depth == 0 && matches!(tok, Tok::Op(op) if is_assignment(op)) {
            last = Some(index);
        }
        depth = depth_after(depth, tok);
    }
    last.is_some_and(|end| names_in(segment.get(..end).unwrap_or_default(), name))
}

pub(super) fn binds_after(
    toks: &[Tok<'_>],
    keyword: &str,
    name: &str,
    stops: fn(Tok<'_>, u32) -> bool,
) -> bool {
    toks.iter().copied().enumerate().any(|(index, tok)| {
        if !matches!(tok, Tok::Word(word, _) if word == keyword) {
            return false;
        }
        let tail = toks.get(index.saturating_add(1)..).unwrap_or_default();
        let mut depth = 0u32;
        let end = tail
            .iter()
            .copied()
            .position(|each| {
                depth = depth_after(depth, each);
                stops(each, depth)
            })
            .unwrap_or(tail.len());
        names_in(tail.get(..end).unwrap_or_default(), name)
    })
}

pub(super) fn has_unmatched_closer(toks: &[Tok<'_>]) -> bool {
    let mut depth = 0u32;
    toks.iter().copied().any(|tok| {
        let unmatched = depth == 0 && matches!(tok, Tok::Op(")" | "]" | "}"));
        depth = depth_after(depth, tok);
        unmatched
    })
}

pub(super) fn is_assignment(op: &str) -> bool {
    op.ends_with('=') && !matches!(op, "==" | "!=" | "<=" | ">=")
}

pub(super) fn is_binding_statement(from_name: &[Tok<'_>]) -> bool {
    matches!(
        from_name,
        [Tok::Word(_, true), Tok::Op("="), Tok::Str]
            | [Tok::Word(_, true), Tok::Op("="), Tok::Str, Tok::Newline, ..]
    )
}

pub(super) fn is_name(tok: Option<Tok<'_>>, name: &str) -> bool {
    matches!(tok, Some(Tok::Word(word, _)) if word == name)
}

pub(super) fn is_shadowed(source: &str, name: &str) -> bool {
    let normalized = source.replace("\r\n", "\n");
    let toks = tokens(&normalized);
    if has_unmatched_closer(&toks) {
        return true;
    }
    let signature: fn(Tok<'_>, u32) -> bool = |tok, depth| depth == 0 && tok == Tok::Op(")");
    let lambda: fn(Tok<'_>, u32) -> bool =
        |tok, depth| depth == 0 && matches!(tok, Tok::Newline | Tok::Op(":"));
    let target: fn(Tok<'_>, u32) -> bool =
        |tok, _| matches!(tok, Tok::Newline | Tok::Op(":") | Tok::Word("in", _));
    if binds_after(&toks, "def", name, signature)
        || binds_after(&toks, "lambda", name, lambda)
        || binds_after(&toks, "for", name, target)
    {
        return true;
    }
    let mut depth = 0u32;
    let mut start = 0;
    for (index, tok) in toks.iter().copied().enumerate() {
        depth = depth_after(depth, tok);
        if depth == 0 && matches!(tok, Tok::Newline | Tok::Op(";" | ":")) {
            if assigns_name(toks.get(start..index).unwrap_or_default(), name) {
                return true;
            }
            start = index.saturating_add(1);
        }
    }
    assigns_name(toks.get(start..).unwrap_or_default(), name)
        || toks.iter().copied().enumerate().any(|(index, tok)| {
            let Tok::Word(word, _) = tok else {
                return false;
            };
            let next = toks.get(index.saturating_add(1)).copied();
            let read = match next {
                None | Some(Tok::Newline) => true,
                Some(Tok::Op(op)) => READ_FOLLOWERS.contains(&op),
                Some(Tok::Str | Tok::Word(..)) => false,
            };
            word == name && !read && !is_binding_statement(toks.get(index..).unwrap_or_default())
        })
}

pub(super) fn names_in(toks: &[Tok<'_>], name: &str) -> bool {
    toks.iter().any(|tok| is_name(Some(*tok), name))
}
