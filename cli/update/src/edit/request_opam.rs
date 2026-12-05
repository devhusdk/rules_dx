use super::{EditError, WidenVersion};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Close,
    Op,
    Open,
    Other(char),
    Str,
}

struct Token {
    end: usize,
    kind: Kind,
    start: usize,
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
                            let _escaped = chars.next();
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
                    let _consumed = chars.next();
                }
                Kind::Op
            }
            '{' => Kind::Open,
            '}' => Kind::Close,
            other => Kind::Other(other),
        };
        out.push(Token { end, kind, start });
    }
    out
}

pub(super) fn plan_opam(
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
    if all.first().map(|tok| tok.kind) != Some(Kind::Other('[')) {
        return Err(unsupported("depends is not a list"));
    }
    let mut depth = 0i32;
    let mut list_end = all.len();
    for (idx, token) in all.iter().enumerate() {
        match token.kind {
            Kind::Open => depth = depth.saturating_add(1),
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Other(']') if depth == 0i32 => {
                list_end = idx;
                break;
            }
            Kind::Str | Kind::Op | Kind::Other(_) => {}
        }
    }
    let list = all
        .get(1..list_end)
        .ok_or_else(|| unsupported("depends is not a list"))?;
    let text_of =
        |tok: &Token| content.get(base.saturating_add(tok.start)..base.saturating_add(tok.end));
    let mut hits = Vec::new();
    let mut nesting = 0i32;
    for (idx, token) in list.iter().enumerate() {
        match token.kind {
            Kind::Open => nesting = nesting.saturating_add(1),
            Kind::Close => nesting = nesting.saturating_sub(1),
            Kind::Str
                if nesting == 0i32
                    && text_of(token).is_some_and(|text| text.trim_matches('"') == package) =>
            {
                hits.push(idx);
            }
            Kind::Str | Kind::Op | Kind::Other(_) => {}
        }
    }
    let index = match *hits.as_slice() {
        [] => return Err(not_found()),
        [ref index] => *index,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let block: Vec<&Token> =
        if list.get(index.saturating_add(1)).map(|tok| tok.kind) == Some(Kind::Open) {
            let mut block_depth = 0i32;
            let mut block = Vec::new();
            for token in list.iter().skip(index.saturating_add(1)) {
                match token.kind {
                    Kind::Open => block_depth = block_depth.saturating_add(1),
                    Kind::Close => block_depth = block_depth.saturating_sub(1),
                    Kind::Str | Kind::Op | Kind::Other(_) => {}
                }
                block.push(token);
                if block_depth == 0i32 {
                    break;
                }
            }
            block
        } else {
            Vec::new()
        };
    let constraints: Vec<&Token> = block
        .windows(3)
        .filter(|word| {
            matches!(
                word,
                [prev, op, val]
                    if op.kind == Kind::Op
                        && matches!(prev.kind, Kind::Open | Kind::Other('&' | '|' | '('))
                        && val.kind == Kind::Str
            )
        })
        .filter_map(|word| word.get(2).copied())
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
