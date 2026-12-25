use core::ops::Range;
use std::rc::Rc;

use serde_json::{Number, Value};
use toml_edit::{Item, Key, TableLike, Value as TomlValue};
use toml_parser::Source;
use toml_parser::lexer::TokenKind;

use crate::node::{At, Content, Declared, Document, Entry, Node, Offsets, Problem, SYNTAX, UNREAD};

pub(crate) fn read(text: &str) -> Result<Vec<Document>, Problem> {
    let offsets = Offsets::new(text);
    let directive = directive(text, &offsets)?;
    let doc = toml_edit::Document::parse(text).map_err(|err| {
        Problem::new(
            offsets.at(err.span().map_or(0, |span| span.start)),
            SYNTAX,
            format!("not validated: {}", err.message()),
        )
    })?;
    let root = Rc::new(Node {
        at: At::START,
        content: table(doc.as_table(), At::START, &offsets),
    });
    Ok(vec![Document::new(directive, root, key_line)?])
}

fn directive_line(path: &str) -> String {
    format!("#:schema {path}")
}

fn key_line(path: &str) -> String {
    format!("\"$schema\" = \"{path}\"")
}

fn schema_path(comment: &str) -> Option<&str> {
    let mut words = comment.strip_prefix("#:")?.split_whitespace();
    (words.next() == Some("schema")).then(|| words.next().unwrap_or_default())
}

fn directive(text: &str, offsets: &Offsets<'_>) -> Result<Option<Declared>, Problem> {
    let mut in_header = true;
    let mut declared = None;
    for token in Source::new(text).lex() {
        match token.kind() {
            TokenKind::Whitespace | TokenKind::Newline => {}
            TokenKind::Comment => {
                let span = token.span();
                let comment = text.get(span.start()..span.end()).unwrap_or_default();
                let at = offsets.at(span.start());
                match schema_path(comment) {
                    None => {}
                    Some(path) if in_header && declared.is_none() && !path.is_empty() => {
                        declared = Some(Declared {
                            at,
                            line: directive_line,
                            path: path.to_owned(),
                        });
                    }
                    Some(_) => {
                        return Err(Problem::new(
                            at,
                            UNREAD,
                            format!(
                                "not validated: `{}` is not read; name one schema, in a line `{}` above the first key or table",
                                comment.trim_end(),
                                directive_line("path/to/schema.json")
                            ),
                        ));
                    }
                }
            }
            _ => in_header = false,
        }
    }
    Ok(declared)
}

fn spanned(span: Option<Range<usize>>, parent: At, offsets: &Offsets<'_>) -> At {
    span.map_or(parent, |found| offsets.at(found.start))
}

fn table(fields: &dyn TableLike, at: At, offsets: &Offsets<'_>) -> Content {
    Content::Map(
        fields
            .iter()
            .map(|(name, item)| {
                let key_at = spanned(fields.key(name).and_then(Key::span), at, offsets);
                Entry {
                    at: key_at,
                    key: name.to_owned(),
                    node: item_node(item, key_at, offsets),
                }
            })
            .collect(),
    )
}

fn item_node(item: &Item, parent: At, offsets: &Offsets<'_>) -> Rc<Node> {
    let at = spanned(item.span(), parent, offsets);
    let content = match *item {
        Item::None => Content::Leaf(Value::Null),
        Item::Value(ref value) => return value_node(value, parent, offsets),
        Item::Table(ref fields) => table(fields, parent, offsets),
        Item::ArrayOfTables(ref tables) => Content::Seq(
            tables
                .iter()
                .map(|fields| {
                    let row = spanned(fields.span(), at, offsets);
                    Rc::new(Node {
                        at: row,
                        content: table(fields, row, offsets),
                    })
                })
                .collect(),
        ),
    };
    Rc::new(Node { at, content })
}

fn value_node(value: &TomlValue, parent: At, offsets: &Offsets<'_>) -> Rc<Node> {
    let at = spanned(value.span(), parent, offsets);
    let content = match *value {
        TomlValue::String(ref text) => Content::Leaf(Value::String(text.value().clone())),
        TomlValue::Integer(ref number) => Content::Leaf(Value::from(*number.value())),
        TomlValue::Float(ref number) => Number::from_f64(*number.value()).map_or_else(
            || Content::NoJson(format!("the number {}", number.value())),
            |found| Content::Leaf(Value::Number(found)),
        ),
        TomlValue::Boolean(ref flag) => Content::Leaf(Value::Bool(*flag.value())),
        TomlValue::Datetime(ref time) => Content::Leaf(Value::String(time.value().to_string())),
        TomlValue::Array(ref items) => Content::Seq(
            items
                .iter()
                .map(|item| value_node(item, at, offsets))
                .collect(),
        ),
        TomlValue::InlineTable(ref fields) => table(fields, at, offsets),
    };
    Rc::new(Node { at, content })
}
