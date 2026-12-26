use core::ops::Range;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use saphyr_parser::{Event, Marker, Parser, ScalarStyle, Tag};
use serde_json::{Number, Value};

use crate::lookalike;
use crate::node::{At, Content, Declared, Document, Entry, Node, Problem, SYNTAX};

const MODELINE: &str = "yaml-language-server:";

enum Frame {
    Map {
        anchor: usize,
        at: At,
        entries: Vec<Entry>,
        key: Option<(At, Key)>,
        merged: Vec<Rc<Node>>,
        odd: bool,
    },
    Seq {
        anchor: usize,
        at: At,
        items: Vec<Rc<Node>>,
    },
}

enum Key {
    Merge,
    Name(String),
    NoJson,
}

#[derive(Default)]
struct Open {
    root: Option<Rc<Node>>,
    start: usize,
}

struct Raw {
    root: Rc<Node>,
    start: usize,
}

#[derive(Default)]
struct Reader {
    anchors: BTreeMap<usize, Rc<Node>>,
    documents: Vec<Raw>,
    open: Open,
    scalars: Vec<Range<usize>>,
    stack: Vec<Frame>,
}

pub(crate) fn read(text: &str) -> Result<Vec<Document>, Problem> {
    let mut reader = Reader::default();
    for item in Parser::new_from_str(text) {
        let (event, span) = item.map_err(|err| {
            Problem::new(
                position(err.marker()),
                SYNTAX,
                format!("not validated: {}", err.info()),
            )
        })?;
        reader.take(event, span.start, span.end);
    }
    let mut modelines = modelines(text, &reader.scalars)?.into_iter().peekable();
    let mut starts: Vec<usize> = reader
        .documents
        .iter()
        .skip(1)
        .map(|raw| raw.start)
        .collect();
    starts.push(usize::MAX);
    reader
        .documents
        .into_iter()
        .zip(starts)
        .map(|(raw, end)| {
            let mut declared: Option<Declared> = None;
            while let Some(line) = modelines.next_if(|line| line.char_index < end) {
                if declared.is_some() {
                    return Err(unread(line.at, &line.text));
                }
                declared = Some(Declared {
                    at: line.at,
                    line: modeline,
                    path: line.path,
                });
            }
            Document::new(declared, raw.root, key_line)
        })
        .collect()
}

fn unread(at: At, line: &str) -> Problem {
    lookalike::unread(
        at,
        line,
        &format!(
            "name one schema per document, in a line `{}`",
            modeline("path/to/schema.json")
        ),
    )
}

fn modeline(path: &str) -> String {
    format!("# {MODELINE} $schema={path}")
}

fn key_line(path: &str) -> String {
    format!("$schema: {path}")
}

fn position(marker: &Marker) -> At {
    At {
        line: marker.line() as u64,
        column: marker.col() as u64 + 1,
    }
}

struct Modeline {
    at: At,
    char_index: usize,
    path: String,
    text: String,
}

fn modelines(text: &str, scalars: &[Range<usize>]) -> Result<Vec<Modeline>, Problem> {
    let mut found = Vec::new();
    let mut start = 0;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let mut previous = ' ';
        for (column, (byte, letter)) in line.char_indices().enumerate() {
            let char_index = start + column;
            let comment = line.get(byte..).unwrap_or_default().trim_end();
            if letter == '#'
                && previous.is_whitespace()
                && !scalars.iter().any(|scalar| scalar.contains(&char_index))
            {
                if lookalike::is_comment(comment) {
                    let at = At {
                        line: index as u64 + 1,
                        column: column as u64 + 1,
                    };
                    let path = schema_path(comment).ok_or_else(|| unread(at, comment))?;
                    found.push(Modeline {
                        at,
                        char_index,
                        path: path.to_owned(),
                        text: comment.to_owned(),
                    });
                }
                break;
            }
            previous = letter;
        }
        start += line.chars().count();
    }
    Ok(found)
}

fn schema_path(comment: &str) -> Option<&str> {
    let settings = comment
        .trim_start_matches('#')
        .trim_start()
        .strip_prefix(MODELINE)?;
    let mut named = settings
        .split_whitespace()
        .filter(|word| word.contains("$schema"));
    match (named.next(), named.next()) {
        (Some(only), None) => only
            .strip_prefix("$schema=")
            .filter(|path| !path.is_empty()),
        _ => None,
    }
}

impl Reader {
    fn take(&mut self, event: Event<'_>, start: Marker, end: Marker) {
        let at = position(&start);
        match event {
            Event::DocumentStart(_) => self.anchors.clear(),
            Event::DocumentEnd => {
                let open = core::mem::take(&mut self.open);
                self.open.start = end.index();
                self.documents.extend(open.root.map(|root| Raw {
                    root,
                    start: open.start,
                }));
            }
            Event::Scalar(text, style, anchor, tag) => {
                self.scalars.push(start.index()..end.index());
                let is_key = matches!(self.stack.last(), Some(&Frame::Map { key: None, .. }));
                if is_key {
                    let merge = text == "<<" && style == ScalarStyle::Plain;
                    let key = if merge {
                        Key::Merge
                    } else {
                        Key::Name(text.clone().into_owned())
                    };
                    self.set_key(at, key);
                    if anchor > 0 {
                        let _new = self
                            .anchors
                            .insert(anchor, Rc::new(scalar(&text, style, tag.as_deref(), at)));
                    }
                } else {
                    self.push(anchor, scalar(&text, style, tag.as_deref(), at));
                }
            }
            Event::Alias(anchor) => {
                let node = self.anchors.get(&anchor).cloned();
                if matches!(self.stack.last(), Some(&Frame::Map { key: None, .. })) {
                    let key = node.as_deref().map_or(Key::NoJson, alias_key);
                    self.set_key(at, key);
                } else {
                    self.push_shared(node.unwrap_or_else(|| {
                        Rc::new(Node {
                            at,
                            content: Content::NoJson("an alias inside its own anchor".to_owned()),
                        })
                    }));
                }
            }
            Event::MappingStart(anchor, _) => self.stack.push(Frame::Map {
                anchor,
                at,
                entries: Vec::new(),
                key: None,
                merged: Vec::new(),
                odd: false,
            }),
            Event::SequenceStart(anchor, _) => self.stack.push(Frame::Seq {
                anchor,
                at,
                items: Vec::new(),
            }),
            Event::MappingEnd | Event::SequenceEnd => self.close(),
            Event::Nothing | Event::StreamStart | Event::StreamEnd => {}
        }
    }

    fn set_key(&mut self, key_at: At, name: Key) {
        if let Some(&mut Frame::Map { ref mut key, .. }) = self.stack.last_mut() {
            *key = Some((key_at, name));
        }
    }

    fn close(&mut self) {
        match self.stack.pop() {
            Some(Frame::Map {
                anchor,
                at,
                entries,
                merged,
                odd,
                ..
            }) => {
                let fields = merge(entries, &merged);
                let content = if odd {
                    Content::OddMap(fields)
                } else {
                    Content::Map(fields)
                };
                self.push(anchor, Node { at, content });
            }
            Some(Frame::Seq { anchor, at, items }) => self.push(
                anchor,
                Node {
                    at,
                    content: Content::Seq(items),
                },
            ),
            None => {}
        }
    }

    fn push(&mut self, anchor: usize, node: Node) {
        let shared = Rc::new(node);
        if anchor > 0 {
            let _new = self.anchors.insert(anchor, Rc::clone(&shared));
        }
        self.push_shared(shared);
    }

    fn push_shared(&mut self, node: Rc<Node>) {
        match self.stack.last_mut() {
            None => self.open.root = Some(node),
            Some(&mut Frame::Seq { ref mut items, .. }) => items.push(node),
            Some(&mut Frame::Map {
                ref mut entries,
                ref mut key,
                ref mut merged,
                ref mut odd,
                ..
            }) => match key.take() {
                Some((at, Key::Name(name))) => entries.push(Entry {
                    at,
                    key: name,
                    node,
                }),
                Some((at, Key::Merge)) => match node.content {
                    Content::Seq(ref items) => merged.extend(items.iter().cloned()),
                    Content::Map(_) => merged.push(node),
                    Content::Leaf(_) | Content::NoJson(_) | Content::OddMap(_) => {
                        entries.push(Entry {
                            at,
                            key: "<<".to_owned(),
                            node,
                        });
                    }
                },
                Some((_, Key::NoJson)) => *odd = true,
                None => *key = Some((node.at, Key::NoJson)),
            },
        }
    }
}

fn alias_key(node: &Node) -> Key {
    match node.content {
        Content::Leaf(Value::String(ref text)) => Key::Name(text.clone()),
        Content::Leaf(ref value) => Key::Name(value.to_string()),
        Content::Map(_) | Content::NoJson(_) | Content::OddMap(_) | Content::Seq(_) => Key::NoJson,
    }
}

fn merge(mut entries: Vec<Entry>, merged: &[Rc<Node>]) -> Vec<Entry> {
    let mut names: BTreeSet<String> = entries.iter().map(|entry| entry.key.clone()).collect();
    for node in merged {
        let Content::Map(ref fields) = node.content else {
            continue;
        };
        for field in fields {
            if names.insert(field.key.clone()) {
                entries.push(Entry {
                    at: field.at,
                    key: field.key.clone(),
                    node: Rc::clone(&field.node),
                });
            }
        }
    }
    entries
}

fn scalar(text: &str, style: ScalarStyle, tag: Option<&Tag>, at: At) -> Node {
    let core = tag.filter(|found| found.is_yaml_core_schema());
    let content = match core.map(|found| found.suffix.as_str()) {
        Some("str") => Content::Leaf(Value::from(text)),
        Some("bool" | "float" | "int" | "null") => plain(text),
        _ if tag.is_none() && style == ScalarStyle::Plain => plain(text),
        _ => Content::Leaf(Value::from(text)),
    };
    Node { at, content }
}

fn plain(text: &str) -> Content {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Content::Leaf(Value::Null),
        "true" | "True" | "TRUE" => return Content::Leaf(Value::Bool(true)),
        "false" | "False" | "FALSE" => return Content::Leaf(Value::Bool(false)),
        _ => {}
    }
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    if matches!(unsigned, ".inf" | ".Inf" | ".INF") || matches!(text, ".nan" | ".NaN" | ".NAN") {
        return Content::NoJson(format!("the number {text}"));
    }
    number(text, unsigned).map_or_else(
        || Content::Leaf(Value::from(text)),
        |found| Content::Leaf(Value::Number(found)),
    )
}

fn number(text: &str, unsigned: &str) -> Option<Number> {
    for (prefix, radix) in [("0o", 8), ("0x", 16)] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return digits
                .chars()
                .all(|digit| digit.is_digit(radix))
                .then(|| u64::from_str_radix(digits, radix).ok().map(Number::from))
                .flatten();
        }
    }
    let bare = text.strip_prefix('+').unwrap_or(text);
    if !unsigned.is_empty() && unsigned.bytes().all(|byte| byte.is_ascii_digit()) {
        if let Ok(found) = bare.parse::<i64>() {
            return Some(Number::from(found));
        }
        if let Ok(found) = bare.parse::<u64>() {
            return Some(Number::from(found));
        }
    }
    let numeric = unsigned.starts_with(|first: char| first.is_ascii_digit() || first == '.')
        && unsigned
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-'));
    numeric
        .then(|| bare.parse::<f64>().ok().and_then(Number::from_f64))
        .flatten()
}
