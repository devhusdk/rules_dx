use std::collections::BTreeMap;

use documentation_ir::proto::{Param, Returns, SymbolKind};
use serde_json::{Map, Value};

use crate::Document;
use crate::item::{Item, child};

const MAX_REFERENCES: usize = 32;

const METHODS: [&str; 9] = [
    "delete", "get", "head", "options", "patch", "post", "put", "query", "trace",
];

#[derive(Debug, thiserror::Error)]
pub enum SpecError {
    #[error("{source_path} names no openapi, swagger or asyncapi version")]
    NoVersion { source_path: String },
    #[error("{source_path} is not valid JSON: {error}")]
    Json {
        error: serde_json::Error,
        source_path: String,
    },
    #[error("{source_path}: cannot resolve $ref '{reference}'")]
    Reference {
        reference: String,
        source_path: String,
    },
    #[error("{source_path} is not valid YAML: {error}")]
    Yaml {
        error: yaml_serde::Error,
        source_path: String,
    },
}

struct Parsed {
    text: String,
    value: Value,
}

#[derive(Default)]
pub(crate) struct Documents {
    by_source: BTreeMap<String, Parsed>,
}

#[derive(Clone, Copy)]
struct Node<'spec> {
    source: &'spec str,
    value: &'spec Value,
}

impl<'spec> Node<'spec> {
    fn entries(self, key: &str) -> impl Iterator<Item = (&'spec str, Self)> {
        self.value
            .get(key)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(move |(name, value)| (name.as_str(), self.with(value)))
    }

    fn get(self, key: &str) -> Option<Self> {
        self.value.get(key).map(|value| self.with(value))
    }

    fn list(self, key: &str) -> impl Iterator<Item = Self> {
        self.value
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(move |value| self.with(value))
    }

    fn reference(self) -> Option<&'spec str> {
        self.value.get("$ref").and_then(Value::as_str)
    }

    fn text(self, key: &str) -> &'spec str {
        self.value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    const fn with(self, value: &'spec Value) -> Self {
        Self {
            source: self.source,
            value,
        }
    }
}

impl Documents {
    pub(crate) fn parse<'doc>(
        documents: impl Iterator<Item = &'doc Document>,
    ) -> Result<Self, SpecError> {
        let mut by_source = BTreeMap::new();
        for document in documents {
            let source_path = document.source.clone();
            let value = if has_json_extension(&document.source) {
                serde_json::from_str(&document.text).map_err(|error| SpecError::Json {
                    error,
                    source_path: source_path.clone(),
                })?
            } else {
                yaml_serde::from_str(&document.text).map_err(|error| SpecError::Yaml {
                    error,
                    source_path: source_path.clone(),
                })?
            };
            let _previous = by_source.insert(
                source_path,
                Parsed {
                    text: document.text.clone(),
                    value,
                },
            );
        }
        Ok(Self { by_source })
    }

    pub(crate) fn items(&self, source: &str, module: &[String]) -> Result<Vec<Item>, SpecError> {
        let no_version = || SpecError::NoVersion {
            source_path: source.to_owned(),
        };
        let (source, parsed) = self
            .by_source
            .get_key_value(source)
            .ok_or_else(no_version)?;
        let mut reader = Reader {
            documents: self,
            items: Vec::new(),
            module,
            text: &parsed.text,
        };
        let root = Node {
            source,
            value: &parsed.value,
        };
        let (format, version) = ["openapi", "swagger", "asyncapi"]
            .into_iter()
            .find_map(|format| Some((format, root.value.get(format)?)))
            .ok_or_else(no_version)?;
        reader.document(root, format, &literal(version));
        if format == "asyncapi" {
            reader.events(root)?;
        } else {
            reader.paths(root, "paths", "")?;
            reader.paths(root, "webhooks", "webhook ")?;
        }
        reader.schemas(root, &["definitions"])?;
        reader.schemas(root, &["components", "schemas"])?;
        Ok(reader.items)
    }

    fn resolve<'spec>(&'spec self, node: Node<'spec>) -> Result<Node<'spec>, SpecError> {
        let mut node = node;
        for _step in 0..MAX_REFERENCES {
            let Some(reference) = node.reference() else {
                return Ok(node);
            };
            node = self
                .target(node.source, reference)
                .ok_or_else(|| unresolved(node.source, reference))?;
        }
        Err(unresolved(
            node.source,
            node.reference().unwrap_or_default(),
        ))
    }

    fn target<'spec>(&'spec self, source: &'spec str, reference: &str) -> Option<Node<'spec>> {
        let (file, pointer) = reference.split_once('#').unwrap_or((reference, ""));
        let (source, parsed) = if file.is_empty() {
            self.by_source.get_key_value(source)?
        } else {
            self.by_source.get_key_value(&relative_to(source, file)?)?
        };
        Some(Node {
            source,
            value: parsed.value.pointer(&percent_decoded(pointer))?,
        })
    }
}

struct Reader<'spec> {
    documents: &'spec Documents,
    items: Vec<Item>,
    module: &'spec [String],
    text: &'spec str,
}

impl<'spec> Reader<'spec> {
    fn channel_item(&mut self, name: &str, channel: Node<'spec>, line: u64) {
        let address = match channel.text("address") {
            "" => name,
            address => address,
        };
        let mut doc = described(channel);
        let parameters: Vec<String> = channel
            .entries("parameters")
            .map(|(key, parameter)| bullet(key, "", parameter.text("description")))
            .collect();
        push_list(&mut doc, "Parameters", &parameters);
        self.push(Item {
            display: Some(name.to_owned()),
            doc,
            kind: SymbolKind::Interface,
            line,
            path: child(self.module, &format!("channel {name}")),
            signature: format!("channel {address}"),
            ..Item::default()
        });
    }

    fn document(&mut self, root: Node<'spec>, format: &str, version: &str) {
        let info = root.get("info");
        let field = |key| info.map_or("", |info| info.text(key));
        let mut signature = format!("{format} {version}");
        if let Some(own) = info.and_then(|info| info.value.get("version")) {
            signature = format!("{} {} ({signature})", field("title"), literal(own));
        }
        self.push(Item {
            doc: joined(&[field("title"), field("summary"), field("description")]),
            kind: SymbolKind::Module,
            line: line_of(self.text, &[format]),
            path: self.module.to_vec(),
            signature: signature.trim().to_owned(),
            ..Item::default()
        });
    }

    fn events(&mut self, root: Node<'spec>) -> Result<(), SpecError> {
        for (name, channel) in root.entries("channels") {
            let line = line_of(self.text, &["channels", name]);
            let channel = self.documents.resolve(channel)?;
            self.channel_item(name, channel, line);
            let path = child(self.module, &format!("channel {name}"));
            for action in ["publish", "subscribe"] {
                if let Some(operation) = channel.get(action) {
                    let message = operation
                        .get("message")
                        .map_or_else(|| "message".to_owned(), message_text);
                    self.push(Item {
                        display: Some(format!("{name} {action}")),
                        doc: described(operation),
                        kind: SymbolKind::Method,
                        line: line_of(self.text, &["channels", name, action]),
                        path: child(&path, action),
                        signature: named(
                            operation.text("operationId"),
                            &format!("{action} {message}"),
                        ),
                        ..Item::default()
                    });
                }
            }
            for (key, message) in channel.entries("messages") {
                if message
                    .reference()
                    .is_none_or(|reference| !reference.starts_with('#'))
                {
                    let message_line = line_of(self.text, &["channels", name, "messages", key]);
                    self.message(&child(&path, key), key, message, message_line)?;
                }
            }
        }
        for (name, operation) in root.entries("operations") {
            let line = line_of(self.text, &["operations", name]);
            let operation = self.documents.resolve(operation)?;
            let messages: Vec<String> = operation.list("messages").map(message_text).collect();
            let channel = operation
                .get("channel")
                .and_then(Node::reference)
                .map_or_else(String::new, reference_name);
            let carried = if messages.is_empty() {
                String::new()
            } else {
                format!(": {}", messages.join(" | "))
            };
            self.push(Item {
                display: Some(name.to_owned()),
                doc: described(operation),
                kind: SymbolKind::Function,
                line,
                path: child(self.module, &format!("operation {name}")),
                signature: format!("{} {channel}{carried}", operation.text("action")),
                ..Item::default()
            });
        }
        if let Some(components) = root.get("components") {
            for (name, message) in components.entries("messages") {
                let line = line_of(self.text, &["components", "messages", name]);
                let path = child(self.module, &format!("message {name}"));
                self.message(&path, name, message, line)?;
            }
        }
        Ok(())
    }

    fn fields(&mut self, path: &[String], display: &str, schema: Node<'spec>, line: u64) {
        let required: Vec<&str> = parts(schema)
            .flat_map(|part| part.list("required"))
            .filter_map(|name| name.value.as_str())
            .collect();
        for (name, property) in parts(schema).flat_map(|part| part.entries("properties")) {
            let field_path = child(path, name);
            if self.items.iter().any(|item| item.path == field_path) {
                continue;
            }
            let mark = if required.contains(&name) { "" } else { "?" };
            let default = property
                .value
                .get("default")
                .map_or_else(String::new, |value| format!(" = {value}"));
            let field_line = self.nested_line(line, name);
            let field_display = format!("{display}.{name}");
            self.push(Item {
                display: Some(field_display.clone()),
                doc: described(property),
                kind: SymbolKind::Field,
                line: field_line,
                path: field_path.clone(),
                signature: format!("{name}{mark}: {}{default}", type_text(property)),
                ..Item::default()
            });
            let inner = property.get("items").unwrap_or(property);
            self.fields(&field_path, &field_display, inner, field_line);
        }
    }

    fn message(
        &mut self,
        path: &[String],
        name: &str,
        message: Node<'spec>,
        line: u64,
    ) -> Result<(), SpecError> {
        let message = self.documents.resolve(message)?;
        let payload = message
            .get("payload")
            .map(|payload| payload.get("schema").unwrap_or(payload));
        let carried =
            payload.map_or_else(String::new, |payload| format!(": {}", type_text(payload)));
        self.push(Item {
            display: Some(name.to_owned()),
            doc: joined(&[&described(message), message.text("title")]),
            kind: SymbolKind::Class,
            line,
            path: path.to_vec(),
            signature: format!("message {name}{carried}"),
            ..Item::default()
        });
        if let Some(payload) = payload {
            self.fields(path, name, payload, line);
        }
        Ok(())
    }

    fn nested_line(&self, line: u64, name: &str) -> u64 {
        let skipped = usize::try_from(line.saturating_sub(1)).unwrap_or(usize::MAX);
        let rest: Vec<&str> = self.text.lines().skip(skipped).collect();
        find_key(&rest, 0, "properties")
            .into_iter()
            .chain(combined_properties(&rest))
            .find_map(|at| find_key(&rest, at, name))
            .map_or(line, |at| line + at as u64)
    }

    fn operation(
        &mut self,
        key: &str,
        name: &str,
        path_item: Node<'spec>,
        operation: Node<'spec>,
        line: u64,
    ) -> Result<(), SpecError> {
        let mut params: Vec<Param> = Vec::new();
        for parameter in path_item
            .list("parameters")
            .chain(operation.list("parameters"))
        {
            let param = parameter_of(self.documents.resolve(parameter)?);
            let same = |known: &&mut Param| {
                known.name == param.name && place_of(known) == place_of(&param)
            };
            match params.iter_mut().find(same) {
                Some(known) => *known = param,
                None => params.push(param),
            }
        }
        if let Some(body) = operation.get("requestBody") {
            let body = self.documents.resolve(body)?;
            params.push(Param {
                name: "body".to_owned(),
                r#type: content_type(body),
                doc: body.text("description").to_owned(),
            });
        }
        let mut responses = Vec::new();
        for (status, response) in operation.entries("responses") {
            if !status.starts_with("x-") {
                let response = self.documents.resolve(response)?;
                responses.push((
                    status,
                    Returns {
                        r#type: content_type(response),
                        doc: response.text("description").to_owned(),
                    },
                ));
            }
        }
        let mut doc = described(operation);
        let inputs: Vec<String> = params
            .iter()
            .map(|param| bullet(&param.name, &param.r#type, &param.doc))
            .collect();
        push_list(&mut doc, "Parameters", &inputs);
        let outputs: Vec<String> = responses
            .iter()
            .map(|(status, response)| bullet(status, &response.r#type, &response.doc))
            .collect();
        push_list(&mut doc, "Responses", &outputs);
        let returns = responses
            .iter()
            .find(|entry| entry.0.starts_with('2'))
            .or_else(|| responses.iter().find(|entry| entry.0 == "default"))
            .map(|entry| entry.1.clone());
        self.push(Item {
            display: Some(name.to_owned()),
            doc,
            kind: SymbolKind::Function,
            line,
            params,
            path: child(self.module, name),
            returns,
            signature: named(operation.text("operationId"), key),
        });
        Ok(())
    }

    fn paths(&mut self, root: Node<'spec>, section: &str, prefix: &str) -> Result<(), SpecError> {
        for (route, path_item) in root.entries(section) {
            if route.starts_with("x-") {
                continue;
            }
            let path_item = self.documents.resolve(path_item)?;
            for method in METHODS {
                if let Some(operation) = path_item.get(method) {
                    let key = format!("{} {route}", method.to_ascii_uppercase());
                    let line = line_of(self.text, &[section, route, method]);
                    self.operation(&key, &format!("{prefix}{key}"), path_item, operation, line)?;
                }
            }
        }
        Ok(())
    }

    fn push(&mut self, item: Item) {
        self.items.push(item);
    }

    fn schemas(&mut self, root: Node<'spec>, section: &[&str]) -> Result<(), SpecError> {
        let Some((last, parents)) = section.split_last() else {
            return Ok(());
        };
        let Some(parent) = parents.iter().try_fold(root, |node, key| node.get(key)) else {
            return Ok(());
        };
        for (name, schema) in parent.entries(last) {
            let keys: Vec<&str> = section.iter().copied().chain([name]).collect();
            let line = line_of(self.text, &keys);
            let schema = if schema
                .reference()
                .is_some_and(|reference| !reference.starts_with('#'))
            {
                self.documents.resolve(schema)?
            } else {
                schema
            };
            self.schema(name, schema, line);
        }
        Ok(())
    }

    fn schema(&mut self, name: &str, schema: Node<'spec>, line: u64) {
        let path = child(self.module, name);
        let doc = joined(&[&described(schema), schema.text("title")]);
        let item = Item {
            display: Some(name.to_owned()),
            doc,
            line,
            path: path.clone(),
            ..Item::default()
        };
        let values: Vec<&Value> = schema.list("enum").map(|value| value.value).collect();
        if !values.is_empty() {
            self.push(Item {
                kind: SymbolKind::Enum,
                signature: format!("enum {name}: {}", scalar_type(schema)),
                ..item
            });
            for value in values {
                let text = literal(value);
                self.push(Item {
                    display: Some(format!("{name}.{text}")),
                    kind: SymbolKind::EnumVariant,
                    line,
                    path: child(&path, &text),
                    signature: value.to_string(),
                    ..Item::default()
                });
            }
            return;
        }
        if parts(schema).any(|part| part.value.get("properties").is_some()) {
            let bases: Vec<String> = schema
                .list("allOf")
                .filter_map(Node::reference)
                .map(reference_name)
                .collect();
            let extends = if bases.is_empty() {
                String::new()
            } else {
                format!(": {}", bases.join(" & "))
            };
            self.push(Item {
                kind: SymbolKind::Class,
                signature: format!("object {name}{extends}"),
                ..item
            });
            self.fields(&path, name, schema, line);
            return;
        }
        self.push(Item {
            kind: SymbolKind::TypeAlias,
            signature: format!("type {name} = {}", type_text(schema)),
            ..item
        });
    }
}

fn bullet(name: &str, kind: &str, doc: &str) -> String {
    let kind = if kind.is_empty() {
        String::new()
    } else {
        format!(" (`{kind}`)")
    };
    let doc = doc.split_whitespace().collect::<Vec<_>>().join(" ");
    let doc = if doc.is_empty() {
        doc
    } else {
        format!(": {doc}")
    };
    format!("- `{name}`{kind}{doc}")
}

fn content_type(node: Node<'_>) -> String {
    node.entries("content")
        .find_map(|(_, media)| media.get("schema"))
        .or_else(|| node.get("schema"))
        .map_or_else(String::new, type_text)
}

fn described(node: Node<'_>) -> String {
    let deprecated = node.value.get("deprecated") == Some(&Value::Bool(true));
    joined(&[
        if deprecated { "Deprecated." } else { "" },
        node.text("summary"),
        node.text("description"),
    ])
}

fn combined_properties(lines: &[&str]) -> Vec<usize> {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let Some(start) = find_key(lines, 0, "allOf") else {
        return Vec::new();
    };
    let outer = lines.first().map_or(0, |line| indent(line));
    let found: Vec<(usize, usize)> = lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .take_while(|(_, line)| line.trim().is_empty() || indent(line) > outer)
        .filter_map(|(at, line)| {
            let key = line.trim_start_matches([' ', '-']);
            starts_with_key(key, "properties").then(|| (at, line.len() - key.len()))
        })
        .collect();
    let nearest = found.iter().map(|(_, column)| *column).min();
    found
        .into_iter()
        .filter(|(_, column)| Some(*column) == nearest)
        .map(|(at, _)| at)
        .collect()
}

fn find_key(lines: &[&str], parent: usize, key: &str) -> Option<usize> {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let outer = indent(lines.get(parent)?);
    let mut level = None;
    for (at, line) in lines.iter().enumerate().skip(parent + 1) {
        let text = line.trim_start();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let depth = indent(line);
        if depth <= outer {
            return None;
        }
        if depth == *level.get_or_insert(depth) && starts_with_key(text, key) {
            return Some(at);
        }
    }
    None
}

fn has_json_extension(source: &str) -> bool {
    std::path::Path::new(source)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
}

fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn line_of(text: &str, keys: &[&str]) -> u64 {
    let lines: Vec<&str> = text.lines().collect();
    let Some((first, rest)) = keys.split_first() else {
        return 0;
    };
    let top = lines
        .iter()
        .filter(|line| starts_with_key(line.trim_start(), first))
        .map(|line| line.len() - line.trim_start().len())
        .min();
    let Some(mut at) = lines.iter().position(|line| {
        let trimmed = line.trim_start();
        starts_with_key(trimmed, first) && Some(line.len() - trimmed.len()) == top
    }) else {
        return 0;
    };
    for key in rest {
        match find_key(&lines, at, key) {
            Some(found) => at = found,
            None => break,
        }
    }
    at as u64 + 1
}

fn literal(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn message_text(message: Node<'_>) -> String {
    if let Some(reference) = message.reference() {
        return reference_name(reference);
    }
    let choices: Vec<String> = message.list("oneOf").map(message_text).collect();
    if !choices.is_empty() {
        return choices.join(" | ");
    }
    match (message.text("name"), message.get("payload")) {
        ("", Some(payload)) => type_text(payload),
        ("", None) => "message".to_owned(),
        (name, _) => name.to_owned(),
    }
}

fn named(id: &str, text: &str) -> String {
    if id.is_empty() {
        text.to_owned()
    } else {
        format!("{id}: {text}")
    }
}

fn parameter_of(parameter: Node<'_>) -> Param {
    let place = parameter.text("in");
    let required = parameter.value.get("required") == Some(&Value::Bool(true));
    let kind = match content_type(parameter) {
        kind if kind.is_empty() => type_text(parameter),
        kind => kind,
    };
    let suffix = if required { "" } else { ", optional" };
    Param {
        name: parameter.text("name").to_owned(),
        r#type: format!("{place} {kind}{suffix}").trim().to_owned(),
        doc: parameter.text("description").to_owned(),
    }
}

fn parts(schema: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    std::iter::once(schema).chain(schema.list("allOf"))
}

fn place_of(param: &Param) -> Option<&str> {
    param.r#type.split(' ').next()
}

fn percent_decoded(pointer: &str) -> String {
    let mut bytes = Vec::with_capacity(pointer.len());
    let mut rest = pointer.as_bytes();
    while let Some((first, tail)) = rest.split_first() {
        let escaped = (*first == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        if let Some(byte) = escaped {
            bytes.push(byte);
            rest = tail.get(2..).unwrap_or_default();
        } else {
            bytes.push(*first);
            rest = tail;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn push_list(doc: &mut String, title: &str, entries: &[String]) {
    if !entries.is_empty() {
        *doc = joined(&[doc, &format!("{title}:"), &entries.join("\n")]);
    }
}

fn reference_name(reference: &str) -> String {
    let last = reference.rsplit(['/', '#']).find(|part| !part.is_empty());
    let last = percent_decoded(last.unwrap_or(reference))
        .replace("~1", "/")
        .replace("~0", "~");
    [".yaml", ".yml", ".json"]
        .iter()
        .find_map(|extension| last.strip_suffix(extension))
        .map_or_else(|| last.clone(), str::to_owned)
}

fn relative_to(source: &str, file: &str) -> Option<String> {
    let mut segments: Vec<&str> = source.split('/').collect();
    let _name = segments.pop();
    for part in file.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = segments.pop()?;
            }
            _ => segments.push(part),
        }
    }
    Some(segments.join("/"))
}

fn scalar_type(schema: Node<'_>) -> String {
    let format = schema.text("format");
    let kinds = match schema.value.get("type") {
        Some(Value::Array(kinds)) => kinds.iter().map(literal).collect::<Vec<_>>().join(" | "),
        Some(kind) => literal(kind),
        None => "any".to_owned(),
    };
    if format.is_empty() {
        kinds
    } else {
        format!("{kinds}({format})")
    }
}

fn starts_with_key(line: &str, key: &str) -> bool {
    ["", "\"", "'"].iter().any(|quote| {
        line.strip_prefix(quote)
            .and_then(|rest| rest.strip_prefix(key))
            .and_then(|rest| rest.strip_prefix(quote))
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
    })
}

fn type_text(schema: Node<'_>) -> String {
    if let Some(reference) = schema.reference() {
        return reference_name(reference);
    }
    let base = shape_text(schema);
    if schema.value.get("nullable") == Some(&Value::Bool(true)) {
        format!("{base} | null")
    } else {
        base
    }
}

fn shape_text(schema: Node<'_>) -> String {
    let object = schema.value.as_object();
    let has =
        |key: &str| object.is_some_and(|object: &Map<String, Value>| object.contains_key(key));
    if let Some(value) = schema.value.get("const") {
        return value.to_string();
    }
    if has("enum") {
        return schema
            .list("enum")
            .map(|value| value.value.to_string())
            .collect::<Vec<_>>()
            .join(" | ");
    }
    for (key, glue) in [("oneOf", " | "), ("anyOf", " | "), ("allOf", " & ")] {
        if has(key) {
            return schema
                .list(key)
                .map(type_text)
                .collect::<Vec<_>>()
                .join(glue);
        }
    }
    if let Some(items) = schema.get("items") {
        return format!("array<{}>", type_text(items));
    }
    if has("properties") {
        return "object".to_owned();
    }
    match schema.get("additionalProperties") {
        Some(values) if values.value.is_object() => {
            format!("map<string, {}>", type_text(values))
        }
        _ => scalar_type(schema),
    }
}

fn unresolved(source: &str, reference: &str) -> SpecError {
    SpecError::Reference {
        reference: reference.to_owned(),
        source_path: source.to_owned(),
    }
}
