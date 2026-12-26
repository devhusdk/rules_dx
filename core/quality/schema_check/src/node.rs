use std::collections::BTreeMap;
use std::rc::Rc;

use serde_json::{Map, Value};

use crate::lookalike;

pub(crate) const INVALID: &str = "schema-invalid";
pub(crate) const MISMATCH: &str = "schema-mismatch";
pub(crate) const MISSING: &str = "schema-missing";
pub(crate) const REMOTE: &str = "schema-remote";
pub(crate) const SYNTAX: &str = "syntax";
pub(crate) const UNREAD: &str = "schema-unread";

const MAX_NODES: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct At {
    pub line: u64,
    pub column: u64,
}

impl At {
    pub(crate) const START: Self = Self { line: 1, column: 1 };
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Problem {
    pub at: At,
    pub kind: &'static str,
    pub message: String,
}

impl Problem {
    pub(crate) fn new(at: At, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            at,
            kind,
            message: message.into(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Entry {
    pub at: At,
    pub key: String,
    pub node: Rc<Node>,
}

#[derive(Debug)]
pub(crate) enum Content {
    Leaf(Value),
    Map(Vec<Entry>),
    NoJson(String),
    OddMap(Vec<Entry>),
    Seq(Vec<Rc<Node>>),
}

#[derive(Debug)]
pub(crate) struct Node {
    pub at: At,
    pub content: Content,
}

#[derive(Debug)]
pub(crate) struct Declared {
    pub at: At,
    pub line: fn(&str) -> String,
    pub path: String,
}

#[derive(Debug)]
pub(crate) struct Document {
    pub declared: Option<Declared>,
    pub root: Rc<Node>,
}

impl Document {
    pub(crate) fn new(
        directive: Option<Declared>,
        root: Rc<Node>,
        key_line: fn(&str) -> String,
    ) -> Result<Self, Problem> {
        let declared = match directive {
            Some(directive) => Some(directive),
            None => root_key(&root, key_line)?,
        };
        Ok(Self { declared, root })
    }
}

fn root_key(root: &Node, line: fn(&str) -> String) -> Result<Option<Declared>, Problem> {
    let (Content::Map(ref entries) | Content::OddMap(ref entries)) = root.content else {
        return Ok(None);
    };
    let Some(entry) = entries.iter().find(|entry| lookalike::is_key(&entry.key)) else {
        return Ok(None);
    };
    if entry.key != "$schema" {
        return Err(lookalike::unread(
            entry.at,
            &entry.key,
            &format!("name the schema with `{}`", line("path/to/schema.json")),
        ));
    }
    let found = match entry.node.content {
        Content::Leaf(Value::String(ref path)) => {
            return Ok(Some(Declared {
                at: entry.at,
                line,
                path: path.clone(),
            }));
        }
        Content::Leaf(ref value) => value.to_string(),
        Content::Map(_) | Content::OddMap(_) => "an object".to_owned(),
        Content::NoJson(ref what) => what.clone(),
        Content::Seq(_) => "a list".to_owned(),
    };
    Err(Problem::new(
        entry.at,
        UNREAD,
        format!("not validated: `$schema` is {found}, not the path of a schema file"),
    ))
}

pub(crate) struct Offsets<'text> {
    lines: Vec<usize>,
    text: &'text str,
}

impl<'text> Offsets<'text> {
    pub(crate) fn new(text: &'text str) -> Self {
        let lines = core::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Self { lines, text }
    }

    pub(crate) fn at(&self, byte: usize) -> At {
        let line = self.lines.partition_point(|start| *start <= byte);
        let start = self
            .lines
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or_default();
        let before = self.text.get(start..byte).unwrap_or_default();
        At {
            line: line as u64,
            column: before.chars().count() as u64 + 1,
        }
    }
}

pub(crate) fn child(pointer: &str, token: &str) -> String {
    format!("{pointer}/{}", token.replace('~', "~0").replace('/', "~1"))
}

pub(crate) struct Flat {
    pub positions: BTreeMap<String, At>,
    pub value: Value,
}

impl Flat {
    pub(crate) fn new(root: &Node) -> Result<Self, Problem> {
        let mut positions = BTreeMap::from([(String::new(), root.at)]);
        let value = flatten(root, "", &mut positions)?;
        Ok(Self { positions, value })
    }

    pub(crate) fn at(&self, pointer: &str) -> At {
        let mut rest = pointer;
        loop {
            if let Some(found) = self.positions.get(rest) {
                return *found;
            }
            let Some((parent, _)) = rest.rsplit_once('/') else {
                return At::START;
            };
            rest = parent;
        }
    }
}

fn no_json(at: At, what: &str) -> Problem {
    Problem::new(
        at,
        UNREAD,
        format!("not validated: {what} has no JSON form"),
    )
}

fn flatten(
    node: &Node,
    pointer: &str,
    positions: &mut BTreeMap<String, At>,
) -> Result<Value, Problem> {
    if positions.len() > MAX_NODES {
        return Err(Problem::new(
            node.at,
            UNREAD,
            format!("not validated: the document has more than {MAX_NODES} values"),
        ));
    }
    match node.content {
        Content::Leaf(ref value) => Ok(value.clone()),
        Content::NoJson(ref what) => Err(no_json(node.at, what)),
        Content::OddMap(_) => Err(no_json(node.at, "a mapping key that is not a scalar")),
        Content::Seq(ref items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let path = child(pointer, &index.to_string());
                let _new = positions.insert(path.clone(), item.at);
                flatten(item, &path, positions)
            })
            .collect::<Result<_, _>>()
            .map(Value::Array),
        Content::Map(ref entries) => {
            let mut fields = Map::new();
            for entry in entries {
                let path = child(pointer, &entry.key);
                if positions.insert(path.clone(), entry.at).is_some() {
                    return Err(Problem::new(
                        entry.at,
                        SYNTAX,
                        format!("not validated: the key `{}` is set twice", entry.key),
                    ));
                }
                let value = flatten(&entry.node, &path, positions)?;
                let _new = fields.insert(entry.key.clone(), value);
            }
            Ok(Value::Object(fields))
        }
    }
}
