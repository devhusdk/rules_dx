use documentation_ir::proto::{Param, SymbolKind};

use crate::item::{Item, child, returns};
use crate::lexer::{Cursor, Syntax, SyntaxError};

const SYNTAX: Syntax = Syntax {
    block_comments: true,
    doc_line: None,
    line_comments: &["//", "#"],
    quotes: &['"', '\''],
};

struct Field {
    doc: String,
    line: u64,
    name: String,
    signature: String,
    type_text: String,
}

struct Parser<'text> {
    cursor: Cursor<'text>,
    items: Vec<Item>,
    module: Vec<String>,
}

impl Parser<'_> {
    fn annotations(&mut self) -> Result<(), SyntaxError> {
        if self.cursor.is("(") {
            self.cursor.skip_group()?;
        }
        Ok(())
    }

    fn separator(&mut self) {
        let _found = self.cursor.eat(",") || self.cursor.eat(";");
    }

    fn type_text(&mut self) -> Result<String, SyntaxError> {
        let from = self.cursor.at();
        let name = self.cursor.word()?;
        if matches!(name, "list" | "map" | "set") {
            if self.cursor.eat("cpp_type") {
                self.cursor.advance();
            }
            self.cursor.expect("<")?;
            let _key = self.type_text()?;
            if name == "map" {
                self.cursor.expect(",")?;
                let _value = self.type_text()?;
            }
            self.cursor.expect(">")?;
        }
        let text = self.cursor.source(from, self.cursor.at());
        self.annotations()?;
        Ok(text)
    }

    fn value(&mut self) -> Result<(), SyntaxError> {
        if matches!(self.cursor.text(), "[" | "{") {
            return self.cursor.skip_group();
        }
        if !self.cursor.eat("-") {
            let _plus = self.cursor.eat("+");
        }
        self.cursor.advance();
        if matches!(self.cursor.text(), "-" | "+") {
            self.cursor.advance();
            self.cursor.advance();
        }
        Ok(())
    }

    fn field(&mut self) -> Result<Field, SyntaxError> {
        let doc = self.cursor.doc();
        let line = self.cursor.line();
        let from = self.cursor.at();
        if self.cursor.peek(1) == ":" || self.cursor.is("-") {
            let _minus = self.cursor.eat("-");
            self.cursor.advance();
            self.cursor.expect(":")?;
        }
        if !self.cursor.eat("required") {
            let _optional = self.cursor.eat("optional");
        }
        let type_text = self.type_text()?;
        let _reference = self.cursor.eat("&");
        let name = self.cursor.word()?.to_owned();
        if self.cursor.eat("=") {
            self.value()?;
        }
        self.annotations()?;
        let signature = self.cursor.source(from, self.cursor.at());
        self.separator();
        Ok(Field {
            doc,
            line,
            name,
            signature,
            type_text,
        })
    }

    fn fields(&mut self, end: &str) -> Result<Vec<Field>, SyntaxError> {
        let mut fields = Vec::new();
        while !self.cursor.eat(end) {
            fields.push(self.field()?);
        }
        Ok(fields)
    }

    fn structure(&mut self) -> Result<(), SyntaxError> {
        let (path, mut head) = self.head(SymbolKind::Class)?;
        if self.cursor.eat("xsd_all") {
            head.signature.push_str(" xsd_all");
        }
        self.items.push(head);
        self.cursor.expect("{")?;
        for field in self.fields("}")? {
            self.items.push(Item {
                doc: field.doc,
                kind: SymbolKind::Field,
                line: field.line,
                path: child(&path, &field.name),
                signature: field.signature,
                ..Item::default()
            });
        }
        self.annotations()
    }

    fn head(&mut self, kind: SymbolKind) -> Result<(Vec<String>, Item), SyntaxError> {
        let doc = self.cursor.doc();
        let line = self.cursor.line();
        let from = self.cursor.at();
        self.cursor.advance();
        let path = child(&self.module, self.cursor.word()?);
        let item = Item {
            doc,
            kind,
            line,
            path: path.clone(),
            signature: self.cursor.source(from, self.cursor.at()),
            ..Item::default()
        };
        Ok((path, item))
    }

    fn enumeration(&mut self) -> Result<(), SyntaxError> {
        let (path, head) = self.head(SymbolKind::Enum)?;
        self.items.push(head);
        self.cursor.expect("{")?;
        while !self.cursor.eat("}") {
            let doc = self.cursor.doc();
            let line = self.cursor.line();
            let from = self.cursor.at();
            let name = self.cursor.word()?;
            if self.cursor.eat("=") {
                self.value()?;
            }
            self.annotations()?;
            self.items.push(Item {
                doc,
                kind: SymbolKind::EnumVariant,
                line,
                path: child(&path, name),
                signature: self.cursor.source(from, self.cursor.at()),
                ..Item::default()
            });
            self.separator();
        }
        self.annotations()
    }

    fn service(&mut self) -> Result<(), SyntaxError> {
        let (path, mut head) = self.head(SymbolKind::Interface)?;
        if self.cursor.eat("extends") {
            head.signature.push_str(" extends ");
            head.signature.push_str(self.cursor.word()?);
        }
        self.items.push(head);
        self.cursor.expect("{")?;
        while !self.cursor.eat("}") {
            let method = self.method(&path)?;
            self.items.push(method);
        }
        self.annotations()
    }

    fn method(&mut self, path: &[String]) -> Result<Item, SyntaxError> {
        let doc = self.cursor.doc();
        let line = self.cursor.line();
        let from = self.cursor.at();
        if !self.cursor.eat("oneway") {
            let _async = self.cursor.eat("async");
        }
        let result = self.type_text()?;
        let name = self.cursor.word()?;
        self.cursor.expect("(")?;
        let params = self
            .fields(")")?
            .into_iter()
            .map(|field| Param {
                name: field.name,
                r#type: field.type_text,
                doc: field.doc,
            })
            .collect();
        if self.cursor.eat("throws") {
            self.cursor.expect("(")?;
            let _errors = self.fields(")")?;
        }
        self.annotations()?;
        let signature = self.cursor.source(from, self.cursor.at());
        self.separator();
        Ok(Item {
            doc,
            kind: SymbolKind::Method,
            line,
            params,
            path: child(path, name),
            returns: returns(&result),
            signature,
            ..Item::default()
        })
    }

    fn named_type(&mut self, kind: SymbolKind) -> Result<(), SyntaxError> {
        let doc = self.cursor.doc();
        let line = self.cursor.line();
        let from = self.cursor.at();
        self.cursor.advance();
        let _type = self.type_text()?;
        let path = child(&self.module, self.cursor.word()?);
        if kind == SymbolKind::Constant {
            self.cursor.expect("=")?;
            self.value()?;
        } else {
            self.annotations()?;
        }
        self.items.push(Item {
            doc,
            kind,
            line,
            path,
            signature: self.cursor.source(from, self.cursor.at()),
            ..Item::default()
        });
        self.separator();
        Ok(())
    }

    fn file(&mut self) -> Result<(), SyntaxError> {
        while !self.cursor.is_end() {
            match self.cursor.text() {
                "include" | "cpp_include" => {
                    self.cursor.advance();
                    self.cursor.advance();
                    self.separator();
                }
                "namespace" => {
                    self.cursor.advance();
                    self.cursor.advance();
                    self.cursor.advance();
                    self.annotations()?;
                    self.separator();
                }
                "const" => self.named_type(SymbolKind::Constant)?,
                "typedef" => self.named_type(SymbolKind::TypeAlias)?,
                "enum" => self.enumeration()?,
                "struct" | "union" | "exception" => self.structure()?,
                "service" => self.service()?,
                _ => return Err(self.cursor.unexpected("a definition")),
            }
        }
        Ok(())
    }
}

pub(crate) fn items(text: &str, module: &[String]) -> Result<Vec<Item>, SyntaxError> {
    let mut parser = Parser {
        cursor: Cursor::new(text, SYNTAX)?,
        items: Vec::new(),
        module: module.to_vec(),
    };
    parser.file()?;
    Ok(parser.items)
}
