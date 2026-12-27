use core::iter::Peekable;
use core::str::Chars;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sexp {
    Atom(String),
    List(Vec<Self>),
}

impl Sexp {
    pub(crate) fn atom(&self) -> Option<&str> {
        match self {
            Self::Atom(text) => Some(text),
            Self::List(_) => None,
        }
    }

    pub(crate) fn atoms(&self) -> Vec<&str> {
        match self {
            Self::Atom(text) => vec![text],
            Self::List(items) => items.iter().flat_map(Self::atoms).collect(),
        }
    }

    pub(crate) fn field(&self, key: &str) -> Option<&[Self]> {
        self.items().iter().find_map(|item| item.named(key))
    }

    pub(crate) fn items(&self) -> &[Self] {
        match self {
            Self::Atom(_) => &[],
            Self::List(items) => items,
        }
    }

    pub(crate) fn named(&self, key: &str) -> Option<&[Self]> {
        let (head, rest) = self.items().split_first()?;
        (head.atom() == Some(key)).then_some(rest)
    }

    pub(crate) fn text(&self, key: &str) -> Option<&str> {
        self.field(key)?.first()?.atom()
    }
}

pub(crate) fn parse(text: &str) -> Option<Vec<Sexp>> {
    let mut chars = text.chars().peekable();
    let items = list(&mut chars);
    chars.next().is_none().then_some(items)
}

fn list(chars: &mut Peekable<Chars<'_>>) -> Vec<Sexp> {
    let mut items = Vec::new();
    let mut skipped = false;
    while let Some(&next) = chars.peek() {
        let item = match next {
            ')' => break,
            '(' => {
                let _open = chars.next();
                let inner = list(chars);
                let _close = chars.next_if_eq(&')');
                Sexp::List(inner)
            }
            '"' => {
                let _open = chars.next();
                Sexp::Atom(string(chars))
            }
            ';' => {
                while chars.next_if(|&ch| ch != '\n').is_some() {}
                continue;
            }
            _ if next.is_whitespace() => {
                let _space = chars.next();
                continue;
            }
            _ => match atom(chars).as_str() {
                "#" if chars.next_if_eq(&';').is_some() => {
                    skipped = true;
                    continue;
                }
                word if word.starts_with("#|") => {
                    comment(chars, word);
                    continue;
                }
                word => Sexp::Atom(word.to_owned()),
            },
        };
        if !skipped {
            items.push(item);
        }
        skipped = false;
    }
    items
}

fn atom(chars: &mut Peekable<Chars<'_>>) -> String {
    let mut word = String::new();
    while let Some(ch) =
        chars.next_if(|&ch| !ch.is_whitespace() && !matches!(ch, '(' | ')' | '"' | ';'))
    {
        word.push(ch);
    }
    word
}

fn comment(chars: &mut Peekable<Chars<'_>>, word: &str) {
    let mut tail = word.get(2..).unwrap_or_default().to_owned();
    while !tail.ends_with("|#") {
        let Some(ch) = chars.next() else { return };
        tail.push(ch);
    }
}

fn string(chars: &mut Peekable<Chars<'_>>) -> String {
    let mut text = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => text.push('\n'),
                Some('t') => text.push('\t'),
                Some('\n') => while chars.next_if(|&space| space == ' ').is_some() {},
                Some(other) => text.push(other),
                None => {}
            },
            _ => text.push(ch),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dune_files_are_read_without_their_comments() {
        let files = parse(
            "; top\n(library\n (name a) ; end\n #| block\n (x) |#\n #;(ignored 1)\n (flags \"-w \\\"a\\\"\" :standard))\n(rule b)",
        )
        .expect("a dune file");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].text("name"), Some("a"));
        assert_eq!(
            files[0].atoms(),
            ["library", "name", "a", "flags", "-w \"a\"", ":standard"]
        );
        assert_eq!(files[1].named("rule"), Some(&[Sexp::Atom("b".into())][..]));
    }

    #[test]
    fn a_closing_parenthesis_too_many_is_no_dune_file() {
        assert_eq!(parse("(a))"), None);
    }
}
