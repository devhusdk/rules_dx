use std::collections::BTreeMap;

use saphyr_parser::{Event, Parser, ScalarStyle};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxAt {
    pub col: usize,
    pub detail: String,
    pub line: usize,
}

impl SyntaxAt {
    #[must_use]
    pub fn new(line: usize, col: usize, detail: &str) -> Self {
        Self {
            col,
            detail: detail.to_owned(),
            line,
        }
    }
}

#[derive(Debug)]
pub enum Frame {
    Map {
        expecting_key: bool,
        key: Option<String>,
        pointer: String,
    },
    Seq {
        index: usize,
        pointer: String,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Node<'a> {
    Alias,
    Map,
    Scalar(&'a str, ScalarStyle),
    Seq,
}

#[derive(Debug, Default)]
pub struct Raw {
    pub captured: BTreeMap<String, String>,
    pub empty: bool,
    pub explicit: bool,
    pub pointers: BTreeMap<String, (u64, u64)>,
    pub root: Option<(u64, u64)>,
    pub start_char: usize,
}

#[derive(Debug)]
pub struct Offsets<'a> {
    table: Option<Vec<usize>>,
    text: &'a str,
}

impl<'a> Offsets<'a> {
    #[must_use]
    pub fn byte(&self, char_index: usize) -> usize {
        match self.table {
            None => char_index.min(self.text.len()),
            Some(ref table) => table.get(char_index).copied().unwrap_or(self.text.len()),
        }
    }

    #[must_use]
    pub fn new(text: &'a str) -> Self {
        let table = (!text.is_ascii()).then(|| text.char_indices().map(|(at, _)| at).collect());
        Self { table, text }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Index {
    pub column: u64,
    pub line: u64,
    pub pointers: BTreeMap<String, (u64, u64)>,
}

impl Index {
    fn from_raw(raw: Raw) -> Self {
        let (line, column) = raw.root.unwrap_or((1, 1));
        let mut pointers = raw.pointers;
        let _unused = pointers.entry(String::new()).or_insert((line, column));
        Self {
            column,
            line,
            pointers,
        }
    }

    #[must_use]
    pub fn locate(&self, pointer: &str) -> (u64, u64) {
        let mut at = pointer;
        loop {
            if let Some(found) = self.pointers.get(at) {
                return *found;
            }
            match at.rsplit_once('/') {
                Some((parent, _)) => at = parent,
                None => return (self.line, self.column),
            }
        }
    }

    #[must_use]
    pub fn root_only() -> Self {
        Self {
            column: 1,
            line: 1,
            pointers: BTreeMap::from([(String::new(), (1, 1))]),
        }
    }
}

#[must_use]
pub fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

pub fn value_done(stack: &mut [Frame]) {
    if let Some(&mut Frame::Map {
        ref mut expecting_key,
        ..
    }) = stack.last_mut()
    {
        *expecting_key = true;
    }
}

#[must_use]
pub fn is_null(value: &str, style: ScalarStyle) -> bool {
    style == ScalarStyle::Plain && matches!(value, "" | "~" | "null" | "Null" | "NULL")
}

pub fn on_node(
    raw: &mut Raw,
    stack: &mut Vec<Frame>,
    node: Node<'_>,
    at: (u64, u64),
    line: usize,
    col: usize,
    captured: &[&str],
) -> Result<(), SyntaxAt> {
    let pointer = match stack.last_mut() {
        None => {
            raw.root = Some(at);
            raw.empty = matches!(node, Node::Scalar(value, style) if is_null(value, style));
            String::new()
        }
        Some(&mut Frame::Map {
            ref mut expecting_key,
            ref mut key,
            ref mut pointer,
        }) => {
            if *expecting_key {
                let Node::Scalar(name, _) = node else {
                    return Err(SyntaxAt::new(
                        line,
                        col,
                        "a mapping, sequence or alias used as a key",
                    ));
                };
                let child = format!("{pointer}/{}", escape(name));
                let _unused1 = raw.pointers.entry(child).or_insert(at);
                *key = Some(name.to_owned());
                *expecting_key = false;
                return Ok(());
            }
            format!("{pointer}/{}", escape(key.as_deref().unwrap_or_default()))
        }
        Some(&mut Frame::Seq {
            ref mut index,
            ref mut pointer,
        }) => {
            let child = format!("{pointer}/{index}");
            *index += 1;
            child
        }
    };
    let _unused2 = raw.pointers.entry(pointer.clone()).or_insert(at);
    match node {
        Node::Scalar(value, _) => {
            if let Some(slot) = captured.iter().find(|slot| **slot == pointer) {
                let _unused3 = raw.captured.insert((*slot).to_owned(), value.to_owned());
            }
            value_done(stack);
        }
        Node::Alias => value_done(stack),
        Node::Map => stack.push(Frame::Map {
            expecting_key: true,
            key: None,
            pointer,
        }),
        Node::Seq => stack.push(Frame::Seq { index: 0, pointer }),
    }
    Ok(())
}

pub fn scan_yaml(text: &str, captured: &[&str]) -> Result<Vec<Raw>, SyntaxAt> {
    let mut done = Vec::new();
    let mut current: Option<Raw> = None;
    let mut stack: Vec<Frame> = Vec::new();
    for item in Parser::new_from_str(text) {
        let (event, span) =
            item.map_err(|err| SyntaxAt::new(err.marker().line(), err.marker().col(), err.info()))?;
        let (line, col) = (span.start.line(), span.start.col());
        let at = (line.max(1) as u64, col as u64 + 1);
        let node = match &event {
            &Event::DocumentStart(explicit) => {
                current = Some(Raw {
                    explicit,
                    start_char: span.start.index(),
                    ..Raw::default()
                });
                stack.clear();
                None
            }
            &Event::DocumentEnd => {
                done.extend(current.take());
                None
            }
            &Event::Scalar(ref value, style, ..) => Some(Node::Scalar(value, style)),
            &Event::MappingStart(..) => Some(Node::Map),
            &Event::SequenceStart(..) => Some(Node::Seq),
            &Event::Alias(_) => Some(Node::Alias),
            &Event::MappingEnd | &Event::SequenceEnd => {
                let _unused = stack.pop();
                value_done(&mut stack);
                None
            }
            &Event::Nothing | &Event::StreamStart | &Event::StreamEnd => None,
        };
        if let (Some(node), Some(raw)) = (node, current.as_mut()) {
            on_node(raw, &mut stack, node, at, line, col, captured)?;
        }
    }
    done.extend(current);
    Ok(done)
}

pub fn yaml_documents(text: &str) -> Result<Vec<Index>, SyntaxAt> {
    Ok(scan_yaml(text, &[])?
        .into_iter()
        .map(Index::from_raw)
        .collect())
}

#[must_use]
pub fn json_index(text: &str) -> Index {
    match scan_yaml(text, &[]) {
        Ok(mut raws) if raws.len() == 1 => Index::from_raw(raws.remove(0)),
        _ => Index::root_only(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_anchors_aliases_and_styles() {
        let text = "base: &b\n  x: 1\nuse: *b\nflow: {a: [1, 2], b: c}\n";
        let docs = yaml_documents(text).expect("yaml");
        assert_eq!(docs.len(), 1);
        let doc = &docs[0];
        assert_eq!(doc.locate("/base/x"), (2, 3));
        assert_eq!(doc.locate("/use"), (3, 1));
        assert_eq!(doc.locate("/flow/a/1"), (4, 15));
        assert_eq!(doc.locate("/flow/b"), (4, 19));
        assert_eq!(doc.locate("/flow/missing/deeper"), (4, 1));
    }

    #[test]
    fn yaml_columns_count_chars() {
        let first = yaml_documents("\u{e5}\u{e5}: 1\nk: \u{f8}\u{f8}\nz: 2\n").expect("yaml");
        assert_eq!(first[0].locate("/z"), (3, 1));
        let second = yaml_documents("k: { \u{f8}: 1, b: 2 }\n").expect("yaml");
        assert_eq!(second[0].locate("/k/b"), (1, 12));
    }

    #[test]
    fn yaml_syntax_errors_and_many_documents() {
        let _unused = yaml_documents("a: [1\nb: 2\n").unwrap_err();
        assert_eq!(yaml_documents("a: 1\n---\nb: 2\n").expect("yaml").len(), 2);
    }

    #[test]
    fn json_goes_through_the_yaml_scanner_with_a_root_fallback() {
        let index = json_index("{\n  \"a\": [\n    1\n  ]\n}");
        assert_eq!(index.locate("/a/0"), (3, 5));
        let broken = json_index("{\"a\": ");
        assert_eq!(broken.locate("/a"), (1, 1));
    }

    #[test]
    fn escape_follows_json_pointer() {
        assert_eq!(escape("a/b~c"), "a~1b~0c");
    }
}
