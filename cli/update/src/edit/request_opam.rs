use super::{EditError, WidenVersion};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Str,
    Op,
    Open,
    Close,
    Other(char),
}

struct Token {
    kind: Kind,
    start: usize,
    end: usize,
}

fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        let mut end = start.saturating_add(ch.len_utf8());
        let kind = match ch {
            _ if ch.is_whitespace() => continue,
            '#' => {
                for (_, rest) in chars.by_ref() {
                    if rest == '\n' {
                        break;
                    }
                }
                continue;
            }
            '"' => {
                while let Some((at, rest)) = chars.next() {
                    end = at.saturating_add(rest.len_utf8());
                    match rest {
                        '\\' => {
                            drop(chars.next());
                        }
                        '"' => break,
                        _ => {}
                    }
                }
                Kind::Str
            }
            '=' | '<' | '>' | '!' => {
                while let Some(&(at, rest)) = chars.peek() {
                    if !matches!(rest, '=' | '<' | '>' | '!') {
                        break;
                    }
                    end = at.saturating_add(rest.len_utf8());
                    drop(chars.next());
                }
                Kind::Op
            }
            '{' => Kind::Open,
            '}' => Kind::Close,
            other => Kind::Other(other),
        };
        out.push(Token { kind, start, end });
    }
    out
}

fn step(depth: i32, kind: Kind) -> i32 {
    match kind {
        Kind::Open => depth.saturating_add(1),
        Kind::Close => depth.saturating_sub(1),
        Kind::Str | Kind::Op | Kind::Other(_) => depth,
    }
}

fn list_end_of(all: &[Token]) -> usize {
    let mut depth: i32 = 0;
    for (i, token) in all.iter().enumerate() {
        if token.kind == Kind::Other(']') && depth == 0 {
            return i;
        }
        depth = step(depth, token.kind);
    }
    all.len()
}

fn block_after(list: &[Token], index: usize) -> Vec<&Token> {
    let from = index.saturating_add(1);
    if list.get(from).map(|token| token.kind) != Some(Kind::Open) {
        return Vec::new();
    }
    let mut depth: i32 = 0;
    let mut block = Vec::new();
    for token in list.iter().skip(from) {
        depth = step(depth, token.kind);
        block.push(token);
        if depth == 0 {
            break;
        }
    }
    block
}

pub(in super) fn plan_opam(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Opam(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected an opam version".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let not_found = || EditError::NotFound {
        manifest: manifest.to_owned(),
        package: package.to_owned(),
    };
    let start = content.find("depends:").ok_or_else(not_found)?;
    let base = start.saturating_add("depends:".len());
    let all = tokens(content.get(base..).ok_or_else(not_found)?);
    if all.first().map(|token| token.kind) != Some(Kind::Other('[')) {
        return Err(unsupported("depends is not a list"));
    }
    let list = all
        .get(1..list_end_of(&all))
        .ok_or_else(|| unsupported("depends is not a list"))?;
    let text_of = |token: &Token| {
        content.get(base.saturating_add(token.start)..base.saturating_add(token.end))
    };
    let mut hits = Vec::new();
    let mut depth: i32 = 0;
    for (i, token) in list.iter().enumerate() {
        if token.kind == Kind::Str
            && depth == 0
            && text_of(token).is_some_and(|text| text.trim_matches('"') == package)
        {
            hits.push(i);
        }
        depth = step(depth, token.kind);
    }
    let index = match *hits.as_slice() {
        [] => return Err(not_found()),
        [only] => only,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let block = block_after(list, index);
    let constraints: Vec<&Token> = block
        .windows(3)
        .filter(|window| {
            matches!(
                *window,
                [prev, op, val]
                    if op.kind == Kind::Op
                        && matches!(prev.kind, Kind::Open | Kind::Other('&' | '|' | '('))
                        && val.kind == Kind::Str
            )
        })
        .filter_map(|window| window.get(2).copied())
        .collect();
    let [constraint] = *constraints.as_slice() else {
        return Err(unsupported(
            "the dependency needs exactly one literal version constraint",
        ));
    };
    let mut edited = content.to_owned();
    edited.replace_range(
        base.saturating_add(constraint.start).saturating_add(1)
            ..base.saturating_add(constraint.end).saturating_sub(1),
        new,
    );
    Ok(edited)
}
