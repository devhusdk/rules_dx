#[cfg(test)]
#[path = "rust_cfg_tests.rs"]
mod rust_cfg_tests;

use core::iter::Peekable;
use proc_macro2::{Delimiter, TokenStream, TokenTree, token_stream::IntoIter};

pub(crate) struct Platform<'cell> {
    pub(crate) arch: &'cell str,
    pub(crate) os: &'cell str,
    pub(crate) test: Option<bool>,
}

impl<'cell> Platform<'cell> {
    pub(crate) fn of_cell(cell: &'cell str) -> Option<Self> {
        let (os, cpu) = cell.split_once('_')?;
        let arch = match cpu {
            "arm64" => "aarch64",
            "x86_64" => cpu,
            _ => return None,
        };
        matches!(os, "linux" | "macos" | "windows").then_some(Self {
            arch,
            os,
            test: None,
        })
    }

    fn eval(&self, predicate: TokenStream) -> Option<bool> {
        let mut tokens = predicate.into_iter();
        let name = tokens.next()?.to_string();
        match tokens.next() {
            None => match name.as_str() {
                "test" => self.test,
                "unix" => Some(self.os != "windows"),
                "windows" => Some(self.os == "windows"),
                _ => None,
            },
            Some(TokenTree::Group(inner)) => {
                let parts = split_commas(inner.stream());
                let mut values = parts.into_iter().map(|part| self.eval(part));
                match name.as_str() {
                    "all" => decide(values, false),
                    "any" => decide(values, true),
                    "not" => values.next()?.map(|value| !value),
                    _ => None,
                }
            }
            Some(_) => {
                let literal = tokens.next()?.to_string();
                let value = literal.trim_matches('"');
                match name.as_str() {
                    "target_arch" => Some(value == self.arch),
                    "target_family" => Some((value == "windows") == (self.os == "windows")),
                    "target_os" => Some(value == self.os),
                    "target_vendor" => Some(value == self.vendor()),
                    _ => None,
                }
            }
        }
    }

    fn skips(&self, attribute: TokenStream) -> bool {
        let mut tokens = attribute.into_iter();
        let is_cfg = matches!(tokens.next(), Some(TokenTree::Ident(name)) if name == "cfg");
        match tokens.next() {
            Some(TokenTree::Group(predicate)) if is_cfg => {
                self.eval(predicate.stream()) == Some(false)
            }
            _ => false,
        }
    }

    fn vendor(&self) -> &'static str {
        match self.os {
            "macos" => "apple",
            "windows" => "pc",
            _ => "unknown",
        }
    }

    fn visit(&self, stream: TokenStream, out: &mut Vec<(u32, u32)>) {
        let mut tokens = stream.into_iter().peekable();
        while let Some(token) = tokens.next() {
            if let TokenTree::Group(group) = token {
                self.visit(group.stream(), out);
                continue;
            }
            if !is_punct(&token, '#') {
                continue;
            }
            let inner = tokens.next_if(|next| is_punct(next, '!')).is_some();
            let mut skipped = false;
            let mut next = tokens.next_if(is_attribute);
            while let Some(TokenTree::Group(attribute)) = next {
                skipped |= self.skips(attribute.stream());
                next = if !inner && tokens.next_if(|hash| is_punct(hash, '#')).is_some() {
                    tokens.next_if(is_attribute)
                } else {
                    None
                };
            }
            if skipped {
                let last = if inner {
                    tokens.by_ref().last()
                } else {
                    element_end(&mut tokens)
                };
                let end = last.unwrap_or_else(|| token.clone());
                out.push((start_line(&token), end_line(&end)));
            }
        }
    }
}

pub(crate) fn compiled_out(cell: &str, source: &str) -> Vec<(u32, u32)> {
    skipped(Platform::of_cell(cell), source)
}

pub(crate) fn compiled_out_without_tests(cell: &str, source: &str) -> Vec<(u32, u32)> {
    let platform = Platform::of_cell(cell).map(|platform| Platform {
        test: Some(false),
        ..platform
    });
    skipped(platform, source)
}

fn skipped(platform: Option<Platform<'_>>, source: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    if let Some(platform) = platform
        && let Ok(stream) = source.parse()
    {
        platform.visit(stream, &mut out);
    }
    out
}

pub(crate) fn decide(values: impl Iterator<Item = Option<bool>>, deciding: bool) -> Option<bool> {
    let mut known = Some(!deciding);
    for value in values {
        match value {
            Some(found) if found == deciding => return Some(deciding),
            Some(_) => {}
            None => known = None,
        }
    }
    known
}

pub(crate) fn element_end(tokens: &mut Peekable<IntoIter>) -> Option<TokenTree> {
    let mut angles = 0_u32;
    let mut last: Option<TokenTree> = None;
    let mut in_where = false;
    for token in tokens.by_ref() {
        let arrow = last
            .as_ref()
            .is_some_and(|before| is_punct(before, '-') || is_punct(before, '='));
        let ends = match token {
            TokenTree::Group(ref group) => group.delimiter() == Delimiter::Brace,
            TokenTree::Punct(ref punct) => match punct.as_char() {
                ';' => true,
                ',' => angles == 0 && !in_where,
                '<' => {
                    angles += 1;
                    false
                }
                '>' if !arrow => {
                    angles = angles.saturating_sub(1);
                    false
                }
                _ => false,
            },
            TokenTree::Ident(ref name) => {
                in_where |= name == "where";
                false
            }
            TokenTree::Literal(_) => false,
        };
        last = Some(token);
        if ends {
            break;
        }
    }
    last
}

fn end_line(token: &TokenTree) -> u32 {
    u32::try_from(token.span().end().line).unwrap_or(u32::MAX)
}

pub(crate) fn is_attribute(token: &TokenTree) -> bool {
    matches!(token, TokenTree::Group(group) if group.delimiter() == Delimiter::Bracket)
}

pub(crate) fn is_punct(token: &TokenTree, wanted: char) -> bool {
    matches!(token, TokenTree::Punct(punct) if punct.as_char() == wanted)
}

fn split_commas(stream: TokenStream) -> Vec<TokenStream> {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    tokens
        .split(|token| is_punct(token, ','))
        .filter(|part| !part.is_empty())
        .map(|part| part.iter().cloned().collect())
        .collect()
}

pub(crate) fn start_line(token: &TokenTree) -> u32 {
    u32::try_from(token.span().start().line).unwrap_or(u32::MAX)
}
