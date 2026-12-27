extern crate alloc;

#[cfg(test)]
mod lib_tests;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use core::mem;
use documentation_ir::tool::{
    self, FlagError, PathIoError, SourcesError, WriteShardError, path_io,
};
use quick_xml::escape;
use quick_xml::events::BytesStart;

use documentation_ir::proto::{
    DocIr, Extension, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::{extension, is_valid_package, sorted_shard};
use quick_xml::events::Event;
use std::path::Path;

use quick_xml::reader::Reader;

pub use documentation_ir::escape_segment;

const FORMAT: u64 = 1;

#[derive(Debug, thiserror::Error)]
pub enum CcExtractError {
    #[error("bad XML attribute: {detail}")]
    BadAttribute { detail: String },
    #[error("bad XML attribute value: {detail}")]
    BadAttributeValue { detail: String },
    #[error("Doxygen XML text is not valid: {detail}")]
    BadText { detail: String },
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error("invalid package '{package}'")]
    InvalidPackage { package: String },
    #[error(transparent)]
    Io(PathIoError),
    #[error("Doxygen XML is malformed: {detail}")]
    MalformedXml { detail: String },
    #[error("Doxygen XML lists no public {language} API of package '{package}'")]
    NoPublicApi { language: String, package: String },
    #[error("Doxygen XML has no root element")]
    NoRoot,
    #[error(transparent)]
    Sources(SourcesError),
    #[error("Doxygen XML uses unknown entity &{name};")]
    UnknownEntity { name: String },
    #[error("unknown language '{language}', expected cc or cuda")]
    UnknownLanguage { language: String },
    #[error("Doxygen XML closes an unopened element")]
    UnopenedElement,
    #[error("Doxygen XML root is <{root}>, want <doxygen>")]
    WrongRoot { root: String },
    #[error(transparent)]
    Write(WriteShardError),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub language: String,
    pub out: String,
    pub package: String,
    pub srcs: String,
    pub xml: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Node {
    attrs: Vec<(String, String)>,
    children: Vec<Child>,
    name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Child {
    Node(Node),
    Text(String),
}

impl Node {
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Self> {
        self.nodes().filter(move |node| node.name == name)
    }

    fn attr(&self, key: &str) -> &str {
        self.attrs
            .iter()
            .find(|&entry| {
                let candidate_key = &entry.0;
                candidate_key == key
            })
            .map_or("", |entry| {
                let value = &entry.1;
                value.as_str()
            })
    }

    fn first(&self, name: &str) -> Option<&Self> {
        self.nodes().find(|node| node.name == name)
    }

    fn nodes(&self) -> impl Iterator<Item = &Self> {
        self.children.iter().filter_map(|child| match child {
            Child::Node(node) => Some(node),
            &Child::Text(_) => None,
        })
    }

    fn text(&self) -> String {
        let mut out = String::new();
        for child in &self.children {
            match child {
                Child::Text(text) => out.push_str(text),
                Child::Node(node) => out.push_str(&node.text()),
            }
        }
        out
    }
}

#[derive(Default)]
struct Described {
    markdown: String,
    params: BTreeMap<String, String>,
    returns: String,
}

struct Sources {
    by_path: BTreeMap<String, (String, bool)>,
}

impl Sources {
    fn find(&self, file: &str) -> Option<&(String, bool)> {
        let relative = file.trim_start_matches("./");
        self.by_path.get(relative).or_else(|| {
            self.by_path
                .iter()
                .find(|&(exec, _)| exec.ends_with(&format!("/{relative}")))
                .map(|(_, value)| value)
        })
    }

    fn parse(manifest: &str) -> Result<Self, SourcesError> {
        let by_path = tool::parse_sources(manifest)?
            .into_iter()
            .map(|source| (source.exec_path, (source.rel, source.generated)))
            .collect();
        Ok(Self { by_path })
    }
}

struct Draft {
    order: (u8, String, u64),
    path: Vec<String>,
    symbol: Symbol,
}

struct Context<'a> {
    config: String,
    language: &'a str,
    sources: &'a Sources,
}

struct Owner<'a> {
    id: &'a str,
    in_class: bool,
    objective_c: bool,
    path: &'a [String],
}

impl Owner<'_> {
    fn is_objective_c_type(&self) -> bool {
        is_objective_c_type(self.id)
    }

    fn shows(&self, member: &Node) -> bool {
        let access = member.attr("prot");
        access == "public"
            || (access == "protected" && self.objective_c && !self.is_objective_c_type())
    }
}

struct Callable {
    head: String,
    params: Vec<Param>,
    returns: Option<Returns>,
    undocumented: Vec<String>,
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("cc_extract", usage(), parse, run, args)
}

#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: cc_extract --xml DIR --srcs FILE --package NAME --language cc|cuda --out FILE"
}

#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(
        args,
        &["--xml", "--srcs", "--package", "--language", "--out"],
    )?;
    let xml = flags.one("--xml")?;
    let srcs = flags.one("--srcs")?;
    let package = flags.one("--package")?;
    let language = flags.one("--language")?;
    let out = flags.one("--out")?;
    Ok(Options {
        language,
        out,
        package,
        srcs,
        xml,
    })
}

#[inline]
pub fn run(options: &Options) -> Result<(), CcExtractError> {
    let mut documents = Vec::new();
    for path in path_io::read_dir(Path::new(&options.xml)).map_err(CcExtractError::Io)? {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        if !Path::new(&name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("xml"))
            || name == "index.xml"
            || name == "Doxyfile.xml"
        {
            continue;
        }
        let text = path_io::read_to_string(&path).map_err(CcExtractError::Io)?;
        documents.push((name, text));
    }
    documents.sort();
    let manifest = path_io::read_to_string(Path::new(&options.srcs)).map_err(CcExtractError::Io)?;
    let docs: Vec<&str> = documents
        .iter()
        .map(|entry| {
            let text = &entry.1;
            text.as_str()
        })
        .collect();
    let shard = convert(&docs, &manifest, &options.package, &options.language)?;
    tool::write_shard(&options.out, &shard).map_err(CcExtractError::Write)
}

fn element(start: &BytesStart<'_>) -> Result<Node, CcExtractError> {
    let mut node = Node {
        name: String::from_utf8_lossy(start.local_name().as_ref()).into_owned(),
        ..Node::default()
    };
    for raw in start.attributes() {
        let attribute = raw.map_err(|error| CcExtractError::BadAttribute {
            detail: error.to_string(),
        })?;
        let key = String::from_utf8_lossy(attribute.key.local_name().as_ref()).into_owned();
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|error| CcExtractError::BadAttributeValue {
                detail: error.to_string(),
            })?
            .into_owned();
        node.attrs.push((key, value));
    }
    Ok(node)
}

fn parse_xml(text: &str) -> Result<Node, CcExtractError> {
    let mut reader = Reader::from_str(text);
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;
    let push_text = |open_nodes: &mut Vec<Node>, chunk: &str| {
        if let Some(top) = open_nodes.last_mut() {
            match top.children.last_mut() {
                Some(&mut Child::Text(ref mut last)) => last.push_str(chunk),
                _ => top.children.push(Child::Text(chunk.to_owned())),
            }
        }
    };
    loop {
        let event = reader
            .read_event()
            .map_err(|error| CcExtractError::MalformedXml {
                detail: error.to_string(),
            })?;
        match event {
            Event::Start(start) => stack.push(element(&start)?),
            Event::Empty(start) => {
                let node = element(&start)?;
                match stack.last_mut() {
                    Some(top) => top.children.push(Child::Node(node)),
                    None => root = Some(node),
                }
            }
            Event::End(_) => {
                let node = stack.pop().ok_or(CcExtractError::UnopenedElement)?;
                match stack.last_mut() {
                    Some(top) => top.children.push(Child::Node(node)),
                    None => root = Some(node),
                }
            }
            Event::Text(raw) => {
                let content = raw
                    .xml10_content()
                    .map_err(|error| CcExtractError::BadText {
                        detail: error.to_string(),
                    })?;
                push_text(&mut stack, &content);
            }
            Event::CData(raw) => {
                let content = raw.decode().map_err(|error| CcExtractError::BadText {
                    detail: error.to_string(),
                })?;
                push_text(&mut stack, &content);
            }
            Event::GeneralRef(reference) => {
                let char_ref =
                    reference
                        .resolve_char_ref()
                        .map_err(|error| CcExtractError::BadText {
                            detail: error.to_string(),
                        })?;
                let resolved = if let Some(ch) = char_ref {
                    ch.to_string()
                } else {
                    let name = reference
                        .decode()
                        .map_err(|error| CcExtractError::BadText {
                            detail: error.to_string(),
                        })?;
                    let Some(entity) = escape::resolve_predefined_entity(&name) else {
                        return Err(CcExtractError::UnknownEntity {
                            name: name.into_owned(),
                        });
                    };
                    entity.to_owned()
                };
                push_text(&mut stack, &resolved);
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
        }
    }
    root.ok_or(CcExtractError::NoRoot)
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn inline(node: &Node, out: &mut String) {
    for child in &node.children {
        match child {
            Child::Text(text) => out.push_str(text),
            Child::Node(inner) => match inner.name.as_str() {
                "computeroutput" => {
                    let mut code = String::new();
                    inline(inner, &mut code);
                    out.push('`');
                    out.push_str(code.trim());
                    out.push('`');
                }
                "bold" => {
                    out.push_str("**");
                    inline(inner, out);
                    out.push_str("**");
                }
                "emphasis" => {
                    out.push('*');
                    inline(inner, out);
                    out.push('*');
                }
                "linebreak" => out.push('\n'),
                "ulink" => {
                    let mut label = String::new();
                    inline(inner, &mut label);
                    write!(out, "[{}]({})", label.trim(), inner.attr("url")).unwrap_or_default();
                }
                "parameterlist" | "simplesect" | "itemizedlist" | "orderedlist"
                | "programlisting" => {}
                _ => inline(inner, out),
            },
        }
    }
}

fn listing(node: &Node) -> String {
    let mut lines = Vec::new();
    for line in node.all("codeline") {
        let mut text = String::new();
        for highlight in line.all("highlight") {
            for child in &highlight.children {
                match child {
                    Child::Text(content) => text.push_str(content),
                    Child::Node(n) if n.name == "sp" => text.push(' '),
                    Child::Node(n) => text.push_str(&n.text()),
                }
            }
        }
        lines.push(text.trim_end().to_owned());
    }
    format!("```cpp\n{}\n```", lines.join("\n"))
}

fn block(node: &Node, blocks: &mut Vec<String>, described: &mut Described) {
    let mut text = String::new();
    inline(node, &mut text);
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        blocks.push(
            trimmed
                .lines()
                .map(str::trim)
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    for child in node.nodes() {
        match child.name.as_str() {
            "parameterlist" => {
                if child.attr("kind") != "param" && child.attr("kind") != "templateparam" {
                    continue;
                }
                for item in child.all("parameteritem") {
                    let doc = item
                        .first("parameterdescription")
                        .map(|item| paragraphs(item, &mut Described::default()))
                        .unwrap_or_default();
                    for names in item.all("parameternamelist") {
                        for name in names.all("parametername") {
                            for one in name.text().split(',') {
                                let _unused1 =
                                    described.params.insert(one.trim().to_owned(), doc.clone());
                            }
                        }
                    }
                }
            }
            "simplesect" => {
                let body = paragraphs(child, &mut Described::default());
                match child.attr("kind") {
                    "return" => described.returns = body,
                    "see" | "note" | "warning" | "attention" | "remark" | "pre" | "post"
                    | "since" | "version" | "author" | "date" | "copyright" | "invariant"
                    | "par" | "rcs" | "user" | "todo" | "test" | "bug" | "deprecated"
                        if !body.is_empty() =>
                    {
                        let label = match child.attr("kind") {
                            "see" => "See also",
                            "note" => "Note",
                            "warning" => "Warning",
                            "attention" => "Attention",
                            "deprecated" => "Deprecated",
                            other => other,
                        };
                        blocks.push(format!("**{label}:** {body}"));
                    }
                    _ => {}
                }
            }
            "itemizedlist" | "orderedlist" => {
                let ordered = child.name == "orderedlist";
                let items: Vec<String> = child
                    .all("listitem")
                    .enumerate()
                    .map(|(index, item)| {
                        let body = paragraphs(item, &mut Described::default());
                        let marker = if ordered {
                            format!("{}.", index + 1)
                        } else {
                            "-".to_owned()
                        };
                        format!("{marker} {}", body.replace("\n\n", "\n"))
                    })
                    .collect();
                blocks.push(items.join("\n"));
            }
            "programlisting" => blocks.push(listing(child)),
            "para" | "title" | "sect1" | "sect2" | "sect3" | "simplesectsep" => {
                block(child, blocks, described);
            }
            _ => {}
        }
    }
}

fn paragraphs(node: &Node, described: &mut Described) -> String {
    let mut blocks = Vec::new();
    for para in node.all("para") {
        block(para, &mut blocks, described);
    }
    blocks.join("\n\n")
}

fn describe(member: &Node) -> Described {
    let mut described = Described::default();
    let brief = member
        .first("briefdescription")
        .map(|item| paragraphs(item, &mut described))
        .unwrap_or_default();
    let detail = member
        .first("detaileddescription")
        .map(|item| paragraphs(item, &mut described))
        .unwrap_or_default();
    described.markdown = [brief, detail]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    described
}

fn segments(name: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let bytes: Vec<char> = name.chars().collect();
    let mut index = 0;
    while index < bytes.len() {
        let Some(&ch) = bytes.get(index) else {
            break;
        };
        match ch {
            '<' | '(' => depth += 1,
            '>' | ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && ch == ':' && bytes.get(index + 1) == Some(&':') {
            parts.push(mem::take(&mut current));
            index += 2;
            continue;
        }
        current.push(ch);
        index += 1;
    }
    parts.push(current);
    parts.retain(|part| !part.is_empty());
    parts
}

fn qualified(parts: &[String]) -> String {
    parts
        .iter()
        .map(|part| escape_segment(part))
        .collect::<Vec<_>>()
        .join(".")
}

fn type_text(node: Option<&Node>) -> String {
    node.map(|n| squeeze(&n.text())).unwrap_or_default()
}

fn template_prefix(node: &Node) -> String {
    let Some(list) = node.first("templateparamlist") else {
        return String::new();
    };
    let params: Vec<String> = list
        .all("param")
        .map(|item| {
            let kind = type_text(item.first("type"));
            match item.first("declname") {
                Some(name) => format!("{kind} {}", squeeze(&name.text())),
                None => kind,
            }
        })
        .collect();
    format!("template <{}> ", params.join(", "))
}

fn location(node: &Node, context: &Context<'_>) -> Option<(String, u64, bool)> {
    let at = node.first("location")?;
    let file = if at.attr("declfile").is_empty() {
        at.attr("file")
    } else {
        at.attr("declfile")
    };
    let line = if at.attr("declline").is_empty() {
        at.attr("line")
    } else {
        at.attr("declline")
    };
    let &(ref rel, generated) = context.sources.find(file)?;
    Some((rel.clone(), line.parse().unwrap_or(0), generated))
}

fn incomplete_extensions(context: &Context<'_>, undocumented: &[String]) -> Vec<Extension> {
    let mut extensions = vec![extension(
        &format!("{}.config", context.language),
        &context.config,
    )];
    if !undocumented.is_empty() {
        extensions.push(extension(
            &format!("{}.incomplete", context.language),
            &undocumented.join(";"),
        ));
    }
    extensions
}

fn define_signature(member: &Node, name: &str, described: &Described) -> (String, Vec<Param>) {
    let mut params = Vec::new();
    let args: Vec<String> = member
        .all("param")
        .map(|item| squeeze(&item.first("defname").map(Node::text).unwrap_or_default()))
        .collect();
    let head = if member.all("param").next().is_some() {
        format!("{name}({})", args.join(", "))
    } else {
        name.to_owned()
    };
    for arg in &args {
        params.push(Param {
            name: arg.clone(),
            r#type: String::new(),
            doc: described.params.get(arg).cloned().unwrap_or_default(),
        });
    }
    let value = squeeze(&type_text(member.first("initializer")));
    let signature = if value.is_empty() {
        format!("#define {head}")
    } else {
        format!("#define {head} {value}")
    };
    (signature, params)
}

fn is_objective_c_type(compound_id: &str) -> bool {
    ["interface", "protocol", "category"]
        .iter()
        .any(|kind| compound_id.starts_with(kind))
}

fn selector_head(member: &Node, name: &str, ty: &str) -> String {
    let mut head = if member.attr("static") == "yes" {
        "+".to_owned()
    } else {
        "-".to_owned()
    };
    write!(head, " ({ty})").unwrap_or_default();
    let mut params = member.all("param");
    for (index, label) in name.split_inclusive(':').enumerate() {
        if index > 0 {
            head.push(' ');
        }
        head.push_str(label);
        if let Some(param) = label.ends_with(':').then(|| params.next()).flatten() {
            write!(
                head,
                "({}){}",
                type_text(param.first("type")),
                type_text(param.first("declname"))
            )
            .unwrap_or_default();
        }
    }
    for variadic in params {
        write!(head, ", {}", type_text(variadic.first("type"))).unwrap_or_default();
    }
    head
}

fn function_head(member: &Node, name: &str, ty: &str) -> String {
    if type_text(member.first("qualifiedname")).starts_with(['-', '+']) {
        return selector_head(member, name, ty);
    }
    let mut head = template_prefix(member);
    if member.attr("static") == "yes" {
        head.push_str("static ");
    }
    if member.attr("virt") != "non-virtual" {
        head.push_str("virtual ");
    }
    if member.attr("explicit") == "yes" {
        head.push_str("explicit ");
    }
    if !ty.is_empty() {
        head.push_str(ty);
        head.push(' ');
    }
    head.push_str(name);
    head.push_str(&type_text(member.first("argsstring")));
    head
}

fn property_signature(member: &Node, name: &str, ty: &str, objective_c: bool) -> String {
    let read = type_text(member.first("read"));
    let write = type_text(member.first("write"));
    let mut parts = Vec::new();
    if objective_c {
        if !matches!(member.attr("accessor"), "" | "assign") {
            parts.push(member.attr("accessor").to_owned());
        }
        if member.attr("writable") == "no" {
            parts.push("readonly".to_owned());
        }
        if !read.is_empty() {
            parts.push(format!("getter={read}"));
        }
        if !write.is_empty() {
            parts.push(format!("setter={write}"));
        }
        let attributes = if parts.is_empty() {
            String::new()
        } else {
            format!(" ({})", parts.join(", "))
        };
        return format!("@property{attributes} {ty} {name}");
    }
    if !read.is_empty() {
        parts.push(format!(" READ {read}"));
    }
    if !write.is_empty() {
        parts.push(format!(" WRITE {write}"));
    }
    format!("Q_PROPERTY({ty} {name}{})", parts.concat())
}

fn function_signature(member: &Node, name: &str, ty: &str, described: &Described) -> Callable {
    let head = function_head(member, name, ty);
    let mut params = Vec::new();
    let mut returns = None;
    let mut undocumented = Vec::new();
    let mut missing = Vec::new();
    for param in member.all("param") {
        let pname = param
            .first("declname")
            .or_else(|| param.first("defname"))
            .map(|n| squeeze(&n.text()))
            .unwrap_or_default();
        if pname.is_empty() {
            continue;
        }
        let doc = described.params.get(&pname).cloned().unwrap_or_default();
        if doc.is_empty() {
            missing.push(pname.clone());
        }
        params.push(Param {
            name: pname,
            r#type: type_text(param.first("type")),
            doc,
        });
    }
    if !missing.is_empty() {
        undocumented.push(format!("params={}", missing.join(",")));
    }
    let returns_value = !ty.is_empty() && ty != "void" && ty != "auto";
    if returns_value {
        if described.returns.is_empty() {
            undocumented.push("return".to_owned());
        }
        returns = Some(Returns {
            r#type: ty.to_owned(),
            doc: described.returns.clone(),
        });
    }
    Callable {
        head,
        params,
        returns,
        undocumented,
    }
}

fn variable_signature(member: &Node, name: &str, ty: &str, in_class: bool) -> (SymbolKind, String) {
    let constant = ty.contains("constexpr")
        || (ty.starts_with("const ") && !ty.contains('*') && member.attr("static") != "no")
        || (!in_class && ty.starts_with("const ") && !ty.contains('*'));
    let mut head = template_prefix(member);
    if member.attr("static") == "yes" {
        head.push_str("static ");
    }
    write!(head, "{ty} {name}{}", type_text(member.first("argsstring"))).unwrap_or_default();
    let init = type_text(member.first("initializer"));
    if !init.is_empty() {
        head.push(' ');
        head.push_str(&init);
    }
    let kind = if constant {
        SymbolKind::Constant
    } else if in_class {
        SymbolKind::Field
    } else {
        SymbolKind::Variable
    };
    (kind, head)
}

fn member_draft(
    member: &Node,
    owner: &Owner<'_>,
    context: &Context<'_>,
    prefix: &str,
) -> Option<Draft> {
    if !owner.shows(member) {
        return None;
    }
    let name = squeeze(&member.first("name")?.text());
    if name.is_empty() || name.starts_with('@') {
        return None;
    }
    let (file, line, generated) = location(member, context)?;
    let kind = member.attr("kind");
    let described = describe(member);
    let mut undocumented = Vec::new();
    if described.markdown.is_empty() {
        undocumented.push("doc".to_owned());
    }
    let ty = type_text(member.first("type"));
    let mut params = Vec::new();
    let mut returns = None;
    let (symbol_kind, signature) = match kind {
        "define" => {
            let (signature, defined) = define_signature(member, &name, &described);
            params = defined;
            (SymbolKind::Macro, signature)
        }
        "function" | "signal" | "slot" => {
            let callable = function_signature(member, &name, &ty, &described);
            params = callable.params;
            returns = callable.returns;
            undocumented.extend(callable.undocumented);
            let callable_kind = if owner.in_class {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            };
            (callable_kind, callable.head)
        }
        "property" => (
            SymbolKind::Property,
            property_signature(member, &name, &ty, owner.is_objective_c_type()),
        ),
        "variable" => variable_signature(member, &name, &ty, owner.in_class),
        "typedef" => {
            let definition = squeeze(&type_text(member.first("definition")));
            let args = type_text(member.first("argsstring"));
            let template = template_prefix(member);
            (
                SymbolKind::TypeAlias,
                format!("{template}{definition}{args}"),
            )
        }
        "enum" => {
            let keyword = if member.attr("strong") == "yes" {
                "enum class"
            } else {
                "enum"
            };
            let head = if ty.is_empty() {
                format!("{keyword} {name}")
            } else {
                format!("{keyword} {name} : {ty}")
            };
            (SymbolKind::Enum, head)
        }
        _ => return None,
    };
    let mut path = owner.path.to_vec();
    path.push(name);
    let mut extensions = incomplete_extensions(context, &undocumented);
    extensions.sort_by(|item, right| item.key.cmp(&right.key));
    let owner_id = (!owner.path.is_empty() && !owner.id.is_empty())
        .then(|| format!("{prefix}{}", qualified(owner.path)));
    let symbol = Symbol {
        id: String::new(),
        kind: i32::from(symbol_kind),
        signature_text: signature,
        doc_markdown: described.markdown,
        params,
        returns,
        source: Some(SourceRef {
            file: file.clone(),
            line,
            generated,
        }),
        visibility: i32::from(Visibility::Public),
        relations: owner_id.map(|id| Relations {
            member_of: vec![id],
            implements: Vec::new(),
            reexported_as: Vec::new(),
        }),
        extensions,
        display_name: path.join("::"),
        ..Symbol::default()
    };
    Some(Draft {
        order: (1, file, line),
        path,
        symbol,
    })
}

fn enum_values(
    member: &Node,
    enum_path: &[String],
    context: &Context<'_>,
    prefix: &str,
) -> Vec<Draft> {
    let Some((file, line, generated)) = location(member, context) else {
        return Vec::new();
    };
    let enum_id = format!("{prefix}{}", qualified(enum_path));
    member
        .all("enumvalue")
        .filter(|value| value.attr("prot") == "public" || value.attr("prot").is_empty())
        .filter_map(|value| {
            let name = squeeze(&value.first("name")?.text());
            let described = describe(value);
            let mut undocumented = Vec::new();
            if described.markdown.is_empty() {
                undocumented.push("doc".to_owned());
            }
            let init = type_text(value.first("initializer"));
            let signature = if init.is_empty() {
                name.clone()
            } else {
                format!("{name} {init}")
            };
            let mut path = enum_path.to_vec();
            path.push(name);
            let display_name = path.join("::");
            let symbol = Symbol {
                id: String::new(),
                kind: i32::from(SymbolKind::EnumVariant),
                signature_text: signature,
                doc_markdown: described.markdown,
                source: Some(SourceRef {
                    file: file.clone(),
                    line,
                    generated,
                }),
                visibility: i32::from(Visibility::Public),
                relations: Some(Relations {
                    member_of: vec![enum_id.clone()],
                    implements: Vec::new(),
                    reexported_as: Vec::new(),
                }),
                extensions: incomplete_extensions(context, &undocumented),
                display_name,
                ..Symbol::default()
            };
            Some(Draft {
                order: (2, file.clone(), line),
                path,
                symbol,
            })
        })
        .collect()
}

fn objective_c_head(compound: &Node, name: &str) -> String {
    let mut generics = Vec::new();
    let mut parents = Vec::new();
    let mut protocols = Vec::new();
    for base in compound.all("basecompoundref") {
        let text = squeeze(&base.text());
        match text
            .strip_prefix('<')
            .and_then(|rest| rest.strip_suffix('>'))
        {
            None => parents.push(text),
            Some(inner) if compound.attr("kind") == "class" && parents.is_empty() => {
                generics.push(inner.to_owned());
            }
            Some(inner) => protocols.push(inner.to_owned()),
        }
    }
    let mut head = if compound.attr("kind") == "protocol" {
        format!("@protocol {name}")
    } else {
        format!("@interface {}", name.replacen('(', " (", 1))
    };
    if !generics.is_empty() {
        write!(head, "<{}>", generics.join(", ")).unwrap_or_default();
    }
    if !parents.is_empty() {
        write!(head, " : {}", parents.join(", ")).unwrap_or_default();
    }
    if !protocols.is_empty() {
        write!(head, " <{}>", protocols.join(", ")).unwrap_or_default();
    }
    head
}

fn class_draft(
    compound: &Node,
    path: &[String],
    compound_names: &BTreeMap<String, Vec<String>>,
    context: &Context<'_>,
    prefix: &str,
) -> Option<Draft> {
    let kind = compound.attr("kind");
    let (file, line, generated) = location(compound, context)?;
    let described = describe(compound);
    let mut undocumented = Vec::new();
    if described.markdown.is_empty() {
        undocumented.push("doc".to_owned());
    }
    let mut implements: Vec<String> = compound
        .all("basecompoundref")
        .filter(|base| base.attr("prot") == "public")
        .filter_map(|base| compound_names.get(base.attr("refid")))
        .map(|base| format!("{prefix}{}", qualified(base)))
        .collect();
    implements.sort();
    implements.dedup();
    let (_, parent) = path.split_last()?;
    let member_of = if parent.is_empty() {
        Vec::new()
    } else {
        vec![format!("{prefix}{}", qualified(parent))]
    };
    let relations = (!member_of.is_empty() || !implements.is_empty()).then_some(Relations {
        member_of,
        implements,
        reexported_as: Vec::new(),
    });
    let display_name = path.join("::");
    let head = if is_objective_c_type(compound.attr("id")) {
        objective_c_head(compound, &display_name)
    } else {
        format!("{}{kind} {display_name}", template_prefix(compound))
    };
    let symbol_kind = if kind == "protocol" {
        SymbolKind::Interface
    } else {
        SymbolKind::Class
    };
    Some(Draft {
        order: (0, file.clone(), line),
        path: path.to_vec(),
        symbol: Symbol {
            id: String::new(),
            kind: i32::from(symbol_kind),
            signature_text: head,
            doc_markdown: described.markdown,
            source: Some(SourceRef {
                file,
                line,
                generated,
            }),
            visibility: i32::from(Visibility::Public),
            relations,
            extensions: incomplete_extensions(context, &undocumented),
            display_name,
            ..Symbol::default()
        },
    })
}

fn namespace_draft(
    compound: &Node,
    path: Vec<String>,
    context: &Context<'_>,
    prefix: &str,
) -> Option<Draft> {
    let described = describe(compound);
    let mut undocumented = Vec::new();
    if described.markdown.is_empty() {
        undocumented.push("doc".to_owned());
    }
    let (_, parent) = path.split_last()?;
    let relations = (!parent.is_empty()).then(|| Relations {
        member_of: vec![format!("{prefix}{}", qualified(parent))],
        implements: Vec::new(),
        reexported_as: Vec::new(),
    });
    let source = location(compound, context).map(|(file, line, generated)| SourceRef {
        file,
        line,
        generated,
    });
    let display_name = path.join("::");
    Some(Draft {
        order: (
            0,
            source
                .as_ref()
                .map(|item| item.file.clone())
                .unwrap_or_default(),
            source.as_ref().map_or(0, |item| item.line),
        ),
        path,
        symbol: Symbol {
            id: String::new(),
            kind: i32::from(SymbolKind::Module),
            signature_text: format!("namespace {display_name}"),
            doc_markdown: described.markdown,
            source,
            visibility: i32::from(Visibility::Public),
            relations,
            extensions: incomplete_extensions(context, &undocumented),
            display_name,
            ..Symbol::default()
        },
    })
}

fn parse_compounds(documents: &[&str]) -> Result<(String, Vec<Node>), CcExtractError> {
    let mut version = String::new();
    let mut compounds: Vec<Node> = Vec::new();
    for text in documents {
        let root = parse_xml(text)?;
        if root.name != "doxygen" {
            return Err(CcExtractError::WrongRoot { root: root.name });
        }
        if version.is_empty() {
            root.attr("version").clone_into(&mut version);
        }
        compounds.extend(root.all("compounddef").cloned());
    }
    Ok((version, compounds))
}

fn compound_names_of(compounds: &[Node]) -> BTreeMap<String, Vec<String>> {
    compounds
        .iter()
        .filter_map(|item| {
            let name = squeeze(&item.first("compoundname")?.text());
            let shown = if item.attr("kind") == "protocol" {
                name.trim_end_matches("-p")
            } else {
                &name
            };
            Some((item.attr("id").to_owned(), segments(shown)))
        })
        .collect()
}

fn member_key(member: &Node, owner: &Owner<'_>) -> String {
    match member.first("location") {
        Some(at) if owner.is_objective_c_type() => format!(
            "{}:{}:{}",
            at.attr("file"),
            at.attr("line"),
            type_text(member.first("name"))
        ),
        _ => member.attr("id").to_owned(),
    }
}

fn compound_drafts(
    compounds: &[Node],
    compound_names: &BTreeMap<String, Vec<String>>,
    context: &Context<'_>,
    prefix: &str,
) -> Vec<Draft> {
    let mut drafts: Vec<Draft> = Vec::new();
    let mut seen_members: BTreeSet<String> = BTreeSet::new();
    let (categories, types): (Vec<&Node>, Vec<&Node>) = compounds
        .iter()
        .partition(|compound| compound.attr("kind") == "category");
    for compound in types.into_iter().chain(categories) {
        let kind = compound.attr("kind");
        let path = compound_names
            .get(compound.attr("id"))
            .cloned()
            .unwrap_or_default();
        let in_class = matches!(
            kind,
            "class" | "struct" | "union" | "interface" | "protocol" | "category"
        );
        let scoped = in_class || kind == "namespace";
        if scoped
            && (path.is_empty()
                || path.iter().any(|path| path.starts_with('@'))
                || (kind != "namespace" && compound.attr("prot") != "public"))
        {
            continue;
        }
        if in_class {
            drafts.extend(class_draft(
                compound,
                &path,
                compound_names,
                context,
                prefix,
            ));
        }
        let owner = Owner {
            id: if scoped { compound.attr("id") } else { "" },
            in_class,
            objective_c: compound.attr("language") == "Objective-C",
            path: if scoped { &path } else { &[] },
        };
        for section in compound.all("sectiondef") {
            for member in section.all("memberdef") {
                if !seen_members.insert(member_key(member, &owner)) {
                    continue;
                }
                if let Some(draft) = member_draft(member, &owner, context, prefix) {
                    if member.attr("kind") == "enum" {
                        drafts.extend(enum_values(member, &draft.path, context, prefix));
                    }
                    drafts.push(draft);
                }
            }
        }
    }
    drafts
}

#[inline]
pub fn convert(
    documents: &[&str],
    manifest: &str,
    package: &str,
    language: &str,
) -> Result<DocIr, CcExtractError> {
    if !is_valid_package(package) {
        return Err(CcExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    if language != "cc" && language != "cuda" {
        return Err(CcExtractError::UnknownLanguage {
            language: language.to_owned(),
        });
    }
    let sources = Sources::parse(manifest).map_err(CcExtractError::Sources)?;
    let prefix = format!("{language}:{package}:");
    let (version, compounds) = parse_compounds(documents)?;
    let context = Context {
        config: format!("doxygen={version};format={FORMAT}"),
        language,
        sources: &sources,
    };

    let compound_names = compound_names_of(&compounds);
    let mut drafts = compound_drafts(&compounds, &compound_names, &context, &prefix);

    let mut namespaces: BTreeMap<Vec<String>, &Node> = BTreeMap::new();
    for compound in compounds
        .iter()
        .filter(|item| item.attr("kind") == "namespace")
    {
        if let Some(path) = compound_names.get(compound.attr("id")) {
            let _unused3 = namespaces.insert(path.clone(), compound);
        }
    }
    let mut used: BTreeSet<Vec<String>> = BTreeSet::new();
    for draft in &drafts {
        let mut path = draft
            .path
            .split_last()
            .map_or(&[][..], |(_, init)| init)
            .to_vec();
        while !path.is_empty() {
            if namespaces.contains_key(&path) {
                let _unused4 = used.insert(path.clone());
            }
            let _unused5 = path.pop();
        }
    }
    for path in used {
        if let Some(compound) = namespaces.get(&path) {
            drafts.extend(namespace_draft(compound, path, &context, &prefix));
        }
    }

    if drafts.is_empty() {
        return Err(CcExtractError::NoPublicApi {
            language: language.to_owned(),
            package: package.to_owned(),
        });
    }
    drafts.sort_by(|item, right| (&item.path, &item.order).cmp(&(&right.path, &right.order)));
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let mut symbols = Vec::new();
    for mut draft in drafts {
        let base = format!("{prefix}{}", qualified(&draft.path));
        let n = count.entry(base.clone()).or_insert(0);
        *n += 1;
        draft.symbol.id = if *n == 1 { base } else { format!("{base}@{n}") };
        symbols.push(draft.symbol);
    }
    sorted_shard(language, package, symbols).map_err(CcExtractError::InvalidIr)
}
