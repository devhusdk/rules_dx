use documentation_ir::proto::{Param, SymbolKind};

use crate::item::{Item, child, returns};
use crate::lexer::{Cursor, Syntax, SyntaxError};

const SYNTAX: Syntax = Syntax {
    block_comments: true,
    doc_line: Some("///"),
    line_comments: &["//"],
    quotes: &['"', '\''],
};

struct Parser<'text> {
    cursor: Cursor<'text>,
    items: Vec<Item>,
    namespace: Vec<String>,
}

impl Parser<'_> {
    fn declaration(&mut self, kind: SymbolKind, member: SymbolKind) -> Result<(), SyntaxError> {
        let doc = self.cursor.doc();
        let line = self.cursor.line();
        let from = self.cursor.at();
        self.cursor.advance();
        let path = child(&self.namespace, self.cursor.word()?);
        self.cursor.skip_until(&["{"])?;
        self.items.push(Item {
            doc,
            kind,
            line,
            path: path.clone(),
            signature: self.cursor.source(from, self.cursor.at()),
            ..Item::default()
        });
        self.cursor.expect("{")?;
        while !self.cursor.eat("}") {
            let item = self.member(&path, member)?;
            self.items.push(item);
            let _separator = self.cursor.eat(",") || self.cursor.eat(";");
        }
        Ok(())
    }

    fn member(&mut self, path: &[String], kind: SymbolKind) -> Result<Item, SyntaxError> {
        let doc = self.cursor.doc();
        let line = self.cursor.line();
        let from = self.cursor.at();
        let name = self.cursor.word()?;
        let mut item = Item {
            doc,
            kind,
            line,
            path: child(path, name),
            ..Item::default()
        };
        if kind == SymbolKind::Method {
            self.cursor.expect("(")?;
            let request = self.cursor.word()?;
            self.cursor.expect(")")?;
            self.cursor.expect(":")?;
            item.returns = returns(self.cursor.word()?);
            item.params = vec![Param {
                name: "request".to_owned(),
                r#type: request.to_owned(),
                doc: String::new(),
            }];
        }
        self.cursor.skip_until(&[",", ";", "}"])?;
        item.signature = self.cursor.source(from, self.cursor.at());
        Ok(item)
    }

    fn file(&mut self) -> Result<(), SyntaxError> {
        while !self.cursor.is_end() {
            match self.cursor.text() {
                "namespace" => {
                    self.cursor.advance();
                    self.namespace = if self.cursor.is(";") {
                        Vec::new()
                    } else {
                        self.cursor.word()?.split('.').map(str::to_owned).collect()
                    };
                    self.cursor.expect(";")?;
                }
                "table" | "struct" => self.declaration(SymbolKind::Class, SymbolKind::Field)?,
                "enum" | "union" => self.declaration(SymbolKind::Enum, SymbolKind::EnumVariant)?,
                "rpc_service" => self.declaration(SymbolKind::Interface, SymbolKind::Method)?,
                "{" => self.cursor.skip_group()?,
                ";" => self.cursor.advance(),
                "include" | "native_include" | "attribute" | "root_type" | "file_identifier"
                | "file_extension" => self.cursor.skip_past(";")?,
                _ => return Err(self.cursor.unexpected("a definition")),
            }
        }
        Ok(())
    }
}

pub(crate) fn items(text: &str) -> Result<Vec<Item>, SyntaxError> {
    let mut parser = Parser {
        cursor: Cursor::new(text, SYNTAX)?,
        items: Vec::new(),
        namespace: Vec::new(),
    };
    parser.file()?;
    Ok(parser.items)
}
