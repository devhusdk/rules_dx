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
        let at = (line as u64, col as u64 + 1);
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

pub fn strict_yaml(what: &str, text: &str, captured: &[&str]) -> Result<Vec<Raw>, String> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    for item in Parser::new_from_str(body) {
        let (event, _) = item.map_err(|err| format!("{what} is not valid YAML: {err}"))?;
        let tagged = match event {
            Event::Alias(_) => return Err(format!("{what} may not use YAML aliases")),
            Event::Scalar(_, _, _, tag)
            | Event::MappingStart(_, tag)
            | Event::SequenceStart(_, tag) => tag.is_some(),
            Event::Nothing
            | Event::StreamStart
            | Event::StreamEnd
            | Event::DocumentStart(_)
            | Event::DocumentEnd
            | Event::SequenceEnd
            | Event::MappingEnd => false,
        };
        if tagged {
            return Err(format!("{what} may not use YAML tags"));
        }
    }
    let documents = scan_yaml(body, captured).map_err(|err| {
        format!(
            "{what} is not valid YAML at {}:{}: {}",
            err.line + 1,
            err.col + 1,
            err.detail
        )
    })?;
    let merges = documents
        .iter()
        .flat_map(|doc| doc.pointers.keys())
        .any(|pointer| pointer.split('/').any(|part| part == "<<"));
    if merges {
        return Err(format!("{what} may not use YAML merge keys"));
    }
    Ok(documents)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pointers(text: &str) -> Vec<BTreeMap<String, (u64, u64)>> {
        scan_yaml(text, &[])
            .expect("yaml")
            .into_iter()
            .map(|raw| raw.pointers)
            .collect()
    }

    #[test]
    fn yaml_anchors_aliases_and_styles() {
        let docs = pointers("base: &b\n  x: 1\nuse: *b\nflow: {a: [1, 2], b: c}\n");
        assert_eq!(docs.len(), 1);
        let doc = &docs[0];
        assert_eq!(doc["/base/x"], (2, 3));
        assert_eq!(doc["/use"], (3, 1));
        assert_eq!(doc["/flow/a/1"], (4, 15));
        assert_eq!(doc["/flow/b"], (4, 19));
    }

    #[test]
    fn yaml_columns_count_chars() {
        let first = pointers("\u{e5}\u{e5}: 1\nk: \u{f8}\u{f8}\nz: 2\n");
        assert_eq!(first[0]["/z"], (3, 1));
        let second = pointers("k: { \u{f8}: 1, b: 2 }\n");
        assert_eq!(second[0]["/k/b"], (1, 12));
    }

    #[test]
    fn yaml_syntax_errors_and_many_documents() {
        let _unused = scan_yaml("a: [1\nb: 2\n", &[]).unwrap_err();
        assert_eq!(pointers("a: 1\n---\nb: 2\n").len(), 2);
    }

    #[test]
    fn escape_follows_json_pointer() {
        assert_eq!(escape("a/b~c"), "a~1b~0c");
    }
}
