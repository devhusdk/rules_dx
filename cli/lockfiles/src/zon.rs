use alloc::collections::BTreeMap;
use core::mem::take;

use crate::scan::Cursor;
use crate::{Error, checked};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Dependency {
    pub hash: Option<String>,
    pub lazy: bool,
    pub path: Option<String>,
    pub url: Option<String>,
}

impl Dependency {
    fn set(&mut self, field: &str, value: Token<'_>) {
        match (field, value) {
            ("hash", Token::Text(text)) => self.hash = Some(text.to_owned()),
            ("lazy", Token::Word(word)) => self.lazy = word == "true",
            ("path", Token::Text(text)) => self.path = Some(text.to_owned()),
            ("url", Token::Text(text)) => self.url = Some(text.to_owned()),
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
enum Token<'text> {
    Name(&'text str),
    Punct(char),
    Text(&'text str),
    Word(&'text str),
}

fn next_token<'text>(cursor: &mut Cursor<'text>) -> Result<Option<Token<'text>>, Error> {
    while let Some(first) = cursor.peek() {
        let rest = cursor.rest();
        if first.is_whitespace() {
            let _space = cursor.skip(first.len_utf8());
        } else if rest.starts_with("//") {
            let _comment = cursor.rest_of_line();
        } else if rest.starts_with(r"\\") {
            return Ok(Some(Token::Text(cursor.rest_of_line())));
        } else if first == '"' || first == '\'' {
            return cursor.quoted(first).map(|text| Some(Token::Text(text)));
        } else if rest.starts_with("@\"") {
            let _at = cursor.skip(1);
            return cursor.quoted('"').map(|name| Some(Token::Name(name)));
        } else {
            let word = cursor.until(|ch| !ch.is_alphanumeric() && ch != '_');
            return Ok(Some(if word.is_empty() {
                let _punct = cursor.skip(first.len_utf8());
                Token::Punct(first)
            } else {
                Token::Word(word)
            }));
        }
    }
    Ok(None)
}

#[inline]
pub fn dependencies(text: &str) -> Result<BTreeMap<String, Dependency>, Error> {
    let mut cursor = Cursor::new(checked(text)?);
    let mut found: BTreeMap<String, Dependency> = BTreeMap::new();
    let mut open: Vec<&str> = Vec::new();
    let mut name = "";
    let mut field = "";
    let mut after_dot = false;
    while let Some(token) = next_token(&mut cursor)? {
        match token {
            Token::Name(word) | Token::Word(word) if after_dot => name = word,
            Token::Punct('=') => field = take(&mut name),
            Token::Punct(',') => field = "",
            Token::Punct('{') => {
                open.push(take(&mut field));
                if let ["", "dependencies", dependency] = *open.as_slice() {
                    let _previous = found.insert(dependency.to_owned(), Dependency::default());
                }
            }
            Token::Punct('}') => {
                field = "";
                if open.pop().is_none() {
                    return Err(cursor.error("unmatched }"));
                }
            }
            Token::Name(_) | Token::Punct(_) => {}
            Token::Text(_) | Token::Word(_) => {
                if let ["", "dependencies", dependency] = *open.as_slice()
                    && let Some(entry) = found.get_mut(dependency)
                {
                    entry.set(field, token);
                }
            }
        }
        after_dot = matches!(token, Token::Punct('.'));
    }
    if open.is_empty() {
        Ok(found)
    } else {
        Err(cursor.error("missing } at the end of the file"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn foo(url: &str) -> Dependency {
        Dependency {
            hash: Some("h".to_owned()),
            url: Some(url.to_owned()),
            ..Dependency::default()
        }
    }

    #[test]
    fn dependencies_are_read_by_token() {
        for (text, want) in [
            (r#".foo=.{.url="u",.hash="h"}"#, foo("u")),
            (r#".foo = . { .hash = "h", .url = "u", }"#, foo("u")),
            (r#".@"foo" = .{ .url = "u", .hash = "h" }"#, foo("u")),
            (
                r#".foo = .{ .url = "x/a.path", .hash = "h" }"#,
                foo("x/a.path"),
            ),
            (r#".foo = .{ .url = "x//a", .hash = "h" }"#, foo("x//a")),
            (r#".foo = .{ .url = "x\\", .hash = "h" }"#, foo(r"x\\")),
            (r#".foo = .{ .url = "x\"}", .hash = "h" }"#, foo(r#"x\"}"#)),
            (".foo = .{ .url = \"u\", // \"}\n .hash = \"h\" }", foo("u")),
            (
                r#".foo = .{ .url = "u", .hash = "h", .more = .{ .url = "v" } }"#,
                foo("u"),
            ),
            (
                r#".foo = .{ .url = "u", .hash = "h", .lazy = true }"#,
                Dependency {
                    lazy: true,
                    ..foo("u")
                },
            ),
            (
                r#".foo = .{ .path = "../foo" }"#,
                Dependency {
                    path: Some("../foo".to_owned()),
                    ..Dependency::default()
                },
            ),
        ] {
            let zon = format!(
                "\u{feff}// .{{\n.{{ .name = .app, .about = \".dependencies = .{{\", .dependencies = .{{ {text}, .last = .{{}} }}, .paths = .{{ \"src\" }} }}"
            );
            assert_eq!(
                dependencies(&zon),
                Ok(BTreeMap::from([
                    ("foo".to_owned(), want),
                    ("last".to_owned(), Dependency::default()),
                ])),
                "{text}"
            );
        }
    }

    #[test]
    fn only_the_top_level_field_lists_dependencies() {
        for text in [
            "",
            ".{}",
            ".{ .dependencies = .{} }",
            r#".{ .more = .{ .dependencies = .{ .foo = .{ .url = "u" } } } }"#,
        ] {
            assert_eq!(dependencies(text), Ok(BTreeMap::new()), "{text}");
        }
    }

    #[test]
    fn a_broken_manifest_is_an_error_with_its_line() {
        for (text, line, message) in [
            (".{\n .name = \"app", Some(2), "unclosed string on line 2"),
            (".{\n}\n}", Some(3), "unmatched } on line 3"),
            (
                ".{\n .dependencies = .{\n",
                Some(3),
                "missing } at the end of the file on line 3",
            ),
            (
                ".{\n<<<<<<< ours\n}",
                None,
                "merge conflict marker on line 2; resolve the conflict first",
            ),
        ] {
            let error = dependencies(text).expect_err(text);
            assert_eq!((error.line(), error.to_string().as_str()), (line, message));
        }
    }
}
