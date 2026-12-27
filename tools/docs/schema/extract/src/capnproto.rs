use documentation_ir::proto::{Param, SymbolKind};

use crate::item::{Item, child, returns};
use crate::lexer::{Cursor, Syntax, SyntaxError, Token, render};

const SYNTAX: Syntax = Syntax {
    block_comments: false,
    doc_line: None,
    line_comments: &["#"],
    quotes: &['"', '\''],
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Enum,
    Interface,
    Struct,
}

impl Scope {
    const fn member(self) -> SymbolKind {
        match self {
            Self::Enum => SymbolKind::EnumVariant,
            Self::Interface => SymbolKind::Method,
            Self::Struct => SymbolKind::Field,
        }
    }
}

struct Parser<'text> {
    cursor: Cursor<'text>,
    items: Vec<Item>,
}

fn declaration(tokens: &[Token<'_>]) -> Option<(SymbolKind, Scope)> {
    let [keyword, name, ..] = tokens else {
        return None;
    };
    if !name.is_word() {
        return None;
    }
    match keyword.text {
        "annotation" => Some((SymbolKind::Macro, Scope::Struct)),
        "const" => Some((SymbolKind::Constant, Scope::Struct)),
        "enum" => Some((SymbolKind::Enum, Scope::Enum)),
        "interface" => Some((SymbolKind::Interface, Scope::Interface)),
        "struct" => Some((SymbolKind::Class, Scope::Struct)),
        _ => None,
    }
}

fn split_at_depth<'tokens, 'text>(
    tokens: &'tokens [Token<'text>],
    separator: &str,
) -> Vec<&'tokens [Token<'text>]> {
    let mut depth = 0_u32;
    tokens
        .split(|token| {
            match token.text {
                "(" | "[" => depth += 1,
                ")" | "]" => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0 && token.text == separator
        })
        .collect()
}

fn group<'tokens, 'text>(tokens: &'tokens [Token<'text>]) -> Option<&'tokens [Token<'text>]> {
    let [open, inner @ .., close] = tokens else {
        return None;
    };
    (open.text == "(" && close.text == ")").then_some(inner)
}

fn params(tokens: &[Token<'_>]) -> Vec<Param> {
    let Some(inner) = group(tokens) else {
        return vec![Param {
            name: "params".to_owned(),
            r#type: render(tokens),
            doc: String::new(),
        }];
    };
    split_at_depth(inner, ",")
        .into_iter()
        .filter_map(|param| {
            let (name, declared) = param.split_first()?;
            let declared = declared
                .split_first()
                .filter(|(colon, _)| colon.text == ":")
                .map_or(declared, |(_, declared)| declared);
            let text = split_at_depth(declared, "=")
                .first()
                .map_or_else(String::new, |declared| render(declared));
            Some(Param {
                name: name.text.to_owned(),
                r#type: text,
                doc: String::new(),
            })
        })
        .collect()
}

fn method(item: &mut Item, tokens: &[Token<'_>]) {
    let body = match tokens {
        [_, at, _, body @ ..] if at.text == "@" => body,
        _ => return,
    };
    let body = match body {
        [open, ..] if open.text == "[" => body
            .iter()
            .position(|token| token.text == "]")
            .and_then(|end| body.get(end + 1..))
            .unwrap_or_default(),
        _ => body,
    };
    let end = body
        .iter()
        .position(|token| token.text == "$")
        .unwrap_or(body.len());
    let body = body.get(..end).unwrap_or_default();
    let arrow = body
        .windows(2)
        .position(|pair| matches!(pair, [dash, angle] if dash.text == "-" && angle.text == ">"));
    let (input, output) = match arrow {
        Some(arrow) => (body.get(..arrow), body.get(arrow + 2..)),
        None => (Some(body), None),
    };
    item.params = params(input.unwrap_or_default());
    item.returns = output.and_then(|output| returns(&render(output)));
}

impl Parser<'_> {
    fn doc_after(&self, line: u64) -> String {
        let at = self.cursor.at();
        let mut next = line;
        let mut lines = Vec::new();
        let comments = self
            .cursor
            .tokens(at, at + 1)
            .iter()
            .flat_map(|token| &token.comments);
        for comment in comments {
            if comment.line > next + 1 {
                break;
            }
            next = comment.line;
            lines.push(comment.text.as_str());
        }
        lines.join("\n")
    }

    fn block(&mut self, path: &[String], scope: Scope) -> Result<(), SyntaxError> {
        while !self.cursor.is_end() && !self.cursor.is("}") {
            self.statement(path, scope)?;
        }
        Ok(())
    }

    fn statement(&mut self, path: &[String], scope: Scope) -> Result<(), SyntaxError> {
        let from = self.cursor.at();
        let line = self.cursor.line();
        self.cursor.skip_until(&[";", "{"])?;
        let to = self.cursor.at();
        let end_line = self.cursor.line();
        let opens = self.cursor.is("{");
        self.cursor.advance();
        let doc = self.doc_after(end_line);
        let tokens = self.cursor.tokens(from, to);
        let first = tokens.first().map_or("", |token| token.text);
        let second = tokens.get(1).map_or("", |token| token.text);
        let declared = declaration(tokens);
        let member = second == "@" || second == ":";
        let (inner, inner_scope) = if declared.is_none() && !member {
            (path.to_vec(), scope)
        } else {
            let (name, kind, inner_scope) = declared.map_or_else(
                || (first, scope.member(), Scope::Struct),
                |(kind, inner)| (second, kind, inner),
            );
            let mut item = Item {
                doc,
                kind,
                line,
                path: child(path, name),
                signature: render(tokens),
                ..Item::default()
            };
            if kind == SymbolKind::Method {
                method(&mut item, tokens);
            }
            let inner = item.path.clone();
            self.items.push(item);
            (inner, inner_scope)
        };
        if opens {
            self.block(&inner, inner_scope)?;
            self.cursor.expect("}")?;
        }
        Ok(())
    }
}

pub(crate) fn items(text: &str, module: &[String]) -> Result<Vec<Item>, SyntaxError> {
    let mut parser = Parser {
        cursor: Cursor::new(text, SYNTAX)?,
        items: Vec::new(),
    };
    parser.block(module, Scope::Struct)?;
    if !parser.cursor.is_end() {
        return Err(parser.cursor.unexpected("a definition"));
    }
    Ok(parser.items)
}
