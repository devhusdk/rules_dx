use std::rc::Rc;

use jsonc_parser::ast::Value as Ast;
use jsonc_parser::common::Ranged as _;
use jsonc_parser::{
    CollectOptions, CommentCollectionStrategy, ParseOptions, ParseResult, parse_to_ast,
};
use serde_json::Value;

use crate::lookalike;
use crate::node::{Content, Document, Entry, Node, Offsets, Problem, SYNTAX};

const OPTIONS: ParseOptions = ParseOptions {
    allow_comments: true,
    allow_loose_object_property_names: false,
    allow_trailing_commas: true,
    allow_missing_commas: false,
    allow_single_quoted_strings: false,
    allow_hexadecimal_numbers: false,
    allow_unary_plus_numbers: false,
    allow_bare_decimal_point_numbers: false,
    allow_non_finite_numbers: false,
    allow_extended_string_escapes: false,
};

pub(crate) fn read(text: &str) -> Result<Vec<Document>, Problem> {
    let offsets = Offsets::new(text);
    let collect = CollectOptions {
        comments: CommentCollectionStrategy::Separate,
        tokens: false,
    };
    let parsed = parse_to_ast(text, &collect, &OPTIONS).map_err(|err| {
        Problem::new(
            offsets.at(err.range().start),
            SYNTAX,
            format!("not validated: {}", err.kind()),
        )
    })?;
    if let Some((at, line)) = first_lookalike(&parsed) {
        return Err(lookalike::unread(
            offsets.at(at),
            line,
            &format!(
                "name the schema in the top-level object, with `{}`",
                key_line("path/to/schema.json")
            ),
        ));
    }
    parsed
        .value
        .map(|value| Document::new(None, node(&value, &offsets), key_line))
        .into_iter()
        .collect()
}

fn first_lookalike<'text>(parsed: &ParseResult<'text>) -> Option<(usize, &'text str)> {
    parsed
        .comments
        .iter()
        .flat_map(|comments| comments.values())
        .flat_map(|comments| comments.iter())
        .filter_map(|comment| {
            let mut at = comment.range().start + "//".len();
            for line in comment.text().split_inclusive('\n') {
                let shown = line.trim_start();
                if lookalike::is_comment(shown) {
                    return Some((at + line.len() - shown.len(), shown));
                }
                at += line.len();
            }
            None
        })
        .min()
}

fn key_line(path: &str) -> String {
    format!("\"$schema\": \"{path}\"")
}

fn node(value: &Ast<'_>, offsets: &Offsets<'_>) -> Rc<Node> {
    let content = match *value {
        Ast::NullKeyword(_) => Content::Leaf(Value::Null),
        Ast::BooleanLit(ref lit) => Content::Leaf(Value::Bool(lit.value)),
        Ast::StringLit(ref lit) => Content::Leaf(Value::String(lit.value.clone().into_owned())),
        Ast::NumberLit(ref lit) => serde_json::from_str(lit.value).map_or_else(
            |_| Content::NoJson(format!("the number {}", lit.value)),
            Content::Leaf,
        ),
        Ast::Array(ref array) => Content::Seq(
            array
                .elements
                .iter()
                .map(|item| node(item, offsets))
                .collect(),
        ),
        Ast::Object(ref object) => Content::Map(
            object
                .properties
                .iter()
                .map(|property| Entry {
                    at: offsets.at(property.range.start),
                    key: property.name.as_str().to_owned(),
                    node: node(&property.value, offsets),
                })
                .collect(),
        ),
    };
    Rc::new(Node {
        at: offsets.at(value.range().start),
        content,
    })
}
