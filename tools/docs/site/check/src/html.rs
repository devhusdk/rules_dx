#[cfg(test)]
#[path = "html_tests.rs"]
mod html_tests;
use alloc::collections::BTreeMap;
use core::ops::Range;

use html5gum::{DefaultEmitter, HtmlString, Token, Tokenizer};

const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    pub attributes: BTreeMap<String, String>,
    pub children: Vec<Node>,
    pub inner: Range<usize>,
    pub name: String,
    pub outer: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    Text(String),
}

impl Element {
    #[must_use]
    #[inline]
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.get(name).map(String::as_str)
    }

    #[must_use]
    #[inline]
    pub fn elements(&self) -> Vec<&Self> {
        let mut out = Vec::new();
        collect(&self.children, &mut out);
        out
    }

    #[must_use]
    #[inline]
    pub fn named(&self, name: &str) -> Vec<&Self> {
        self.elements()
            .into_iter()
            .filter(|element| element.name == name)
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn text(&self) -> String {
        let mut out = String::new();
        for child in &self.children {
            match *child {
                Node::Element(ref element) => out.push_str(&element.text()),
                Node::Text(ref text) => out.push_str(text),
            }
        }
        out
    }
}

fn collect<'doc>(nodes: &'doc [Node], out: &mut Vec<&'doc Element>) {
    for node in nodes {
        if let Node::Element(ref element) = *node {
            out.push(element);
            collect(&element.children, out);
        }
    }
}

fn string(value: &HtmlString) -> String {
    String::from_utf8_lossy(value).into_owned()
}

fn attach(open: &mut [Element], root: &mut Element, node: Node) {
    open.last_mut().unwrap_or(root).children.push(node);
}

#[must_use]
#[inline]
pub fn parse(html: &str) -> Element {
    let mut emitter = DefaultEmitter::<usize>::new_with_span();
    emitter.naively_switch_states(true);
    let mut root = Element {
        inner: 0..html.len(),
        outer: 0..html.len(),
        ..Element::default()
    };
    let mut open: Vec<Element> = Vec::new();
    for Ok(token) in Tokenizer::new_with_emitter(html, emitter) {
        match token {
            Token::StartTag(tag) => {
                let element = Element {
                    attributes: tag
                        .attributes
                        .iter()
                        .map(|(name, value)| (string(name), string(&value.value)))
                        .collect(),
                    children: Vec::new(),
                    inner: tag.span.end..tag.span.end,
                    name: string(&tag.name),
                    outer: tag.span.start..tag.span.end,
                };
                if tag.self_closing || VOID.contains(&element.name.as_str()) {
                    attach(&mut open, &mut root, Node::Element(element));
                } else {
                    open.push(element);
                }
            }
            Token::EndTag(tag) => {
                let name = string(&tag.name);
                let Some(depth) = open.iter().rposition(|element| element.name == name) else {
                    continue;
                };
                while open.len() > depth {
                    let Some(mut element) = open.pop() else {
                        break;
                    };
                    element.inner.end = tag.span.start;
                    element.outer.end = if open.len() == depth {
                        tag.span.end
                    } else {
                        tag.span.start
                    };
                    attach(&mut open, &mut root, Node::Element(element));
                }
            }
            Token::String(text) => attach(&mut open, &mut root, Node::Text(string(&text.value))),
            Token::Comment(_)
            | Token::Doctype(_)
            | Token::ProcessingInstruction(_)
            | Token::Error(_) => {}
        }
    }
    while let Some(mut element) = open.pop() {
        element.inner.end = html.len();
        element.outer.end = html.len();
        attach(&mut open, &mut root, Node::Element(element));
    }
    root
}
