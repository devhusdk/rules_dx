use core::ops::Range;
use dx_manifest::{Dependency, Error, Format, Manifest, New, keep_operator};
use dx_manifest_code::{Change, Editor, Enclosure, Item, Quote, Reader, Syntax, checked};

#[cfg(test)]
mod tests;

const SYNTAX: Syntax = Syntax {
    file: "a cpanfile",
    advice: "Write each module on its own line, such as `requires 'Moo', '== 2.005005';`",
    line_comments: &["#"],
    block_comments: &[],
    quotes: &[
        Quote {
            mark: "\"",
            code: &["$", "@"],
        },
        Quote {
            mark: "'",
            code: &[],
        },
    ],
    word_lists: &[],
    symbol: None,
    long_brackets: false,
    sigils: false,
    pairs: &["=>"],
    operators: &[],
    constants: &[],
    calls: false,
    trailing_comma: true,
    indent: "    ",
};

const FILE: &str = "the cpanfile";
const DEEPEST: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct Cpanfile;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Contents {
    pub modules: Vec<Module>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Need {
    Requires,
    Recommends,
    Suggests,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Module {
    pub name: String,
    pub version: String,
    pub phase: String,
    pub need: Need,
    pub options: Vec<String>,
    pub line: usize,
    pub span: Range<usize>,
    pub named: Range<usize>,
    pub versioned: Option<Range<usize>>,
    pub nested: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Block {
    pub phase: Option<String>,
    pub enclosure: Enclosure,
}

#[derive(Clone, Debug, Default)]
struct Scope {
    phase: String,
    options: Vec<String>,
    depth: usize,
}

const KEYWORDS: &[(&str, Need, &str)] = &[
    ("requires", Need::Requires, ""),
    ("recommends", Need::Recommends, ""),
    ("suggests", Need::Suggests, ""),
    ("test_requires", Need::Requires, "test"),
    ("build_requires", Need::Requires, "build"),
    ("configure_requires", Need::Requires, "configure"),
    ("author_requires", Need::Requires, "develop"),
];

#[inline]
pub fn parse(text: &str) -> Result<Contents, Error> {
    let mut reader = Reader::new(&SYNTAX, text)?;
    let mut contents = Contents::default();
    let _spans = statements(&mut reader, &mut contents, &Scope::default())?;
    if reader.done() {
        Ok(contents)
    } else {
        Err(reader.unexpected())
    }
}

fn statements(
    reader: &mut Reader<'_>,
    contents: &mut Contents,
    scope: &Scope,
) -> Result<Vec<Range<usize>>, Error> {
    let mut spans = Vec::new();
    while !reader.done() && !reader.at_mark("}") {
        if reader.mark(";") {
            continue;
        }
        let start = reader.start();
        let added = contents.modules.len();
        statement(reader, contents, scope)?;
        if !reader.mark(";") && !reader.done() && !reader.at_mark("}") {
            let line = reader.line();
            return Err(reader.error(line, "a `;` is missing before the statement"));
        }
        let span = start..reader.end();
        for module in contents.modules.iter_mut().skip(added) {
            if module.span.start == start {
                module.span = span.clone();
            }
        }
        for block in &mut contents.blocks {
            if block.enclosure.head.start == start {
                block.enclosure.span = span.clone();
            }
        }
        spans.push(span);
    }
    Ok(spans)
}

fn statement(reader: &mut Reader<'_>, contents: &mut Contents, scope: &Scope) -> Result<(), Error> {
    let start = reader.start();
    let line = reader.line();
    for (keyword, need, phase) in KEYWORDS {
        if !reader.word(keyword) {
            continue;
        }
        let mut items = reader.arguments()?.items.into_iter();
        let Some(module) = items
            .next()
            .and_then(|item| module(reader, start, line, item))
        else {
            return Err(reader.error(line, &format!("`{keyword}` has no module name")));
        };
        let mut module = Module {
            need: *need,
            phase: if phase.is_empty() {
                scope.phase.clone()
            } else {
                (*phase).to_owned()
            },
            nested: scope.depth > 0,
            ..module
        };
        module.options.extend(scope.options.iter().cloned());
        for (at, item) in items.enumerate() {
            match (item.value.name(), &item.key) {
                (Some(version), None) if at == 0 && module.versioned.is_none() => {
                    version.clone_into(&mut module.version);
                    module.versioned = Some(item.span);
                }
                (Some(_), Some(_)) => {
                    module.options.push(reader.written(item.span).to_owned());
                }
                _ => return Err(reader.logic(item.value.line, reader.written(item.span))),
            }
        }
        if module.name != "perl" {
            contents.modules.push(module);
        }
        return Ok(());
    }
    if reader.word("conflicts") || reader.word("mirror") {
        let _arguments = reader.arguments()?;
        return Ok(());
    }
    if reader.word("on") {
        return block(reader, contents, scope, start, true);
    }
    if reader.word("feature") {
        return block(reader, contents, scope, start, false);
    }
    Err(reader.unexpected())
}

fn module(reader: &Reader<'_>, start: usize, line: usize, item: Item) -> Option<Module> {
    let mut module = Module {
        name: String::new(),
        version: String::new(),
        phase: String::new(),
        need: Need::Requires,
        options: Vec::new(),
        line,
        span: start..reader.end(),
        named: item.value.span.clone(),
        versioned: None,
        nested: false,
    };
    if let Some(key) = item.key {
        item.value.name()?.clone_into(&mut module.version);
        module.name = key.text;
        module.named = key.span;
        module.versioned = Some(item.value.span);
    } else {
        item.value.text()?.clone_into(&mut module.name);
    }
    Some(module)
}

fn block(
    reader: &mut Reader<'_>,
    contents: &mut Contents,
    scope: &Scope,
    start: usize,
    is_phase: bool,
) -> Result<(), Error> {
    let line = reader.line();
    let first = reader.value()?;
    let Some(name) = first.name().map(str::to_owned) else {
        return Err(reader.logic(first.line, reader.written(first.span)));
    };
    let mut header = start..reader.end();
    while (reader.mark("=>") || reader.mark(",")) && !reader.at_word("sub") {
        let _value = reader.value()?;
        header.end = reader.end();
    }
    reader.need_word("sub")?;
    reader.need_mark("{")?;
    let head = start..reader.end();
    let mut inner = scope.clone();
    inner.depth = inner.depth.saturating_add(1);
    if inner.depth > DEEPEST {
        return Err(reader.error(line, "the blocks are nested too deep"));
    }
    if is_phase {
        inner.phase = if name == "runtime" {
            String::new()
        } else {
            name
        };
    } else {
        inner.options.push(reader.written(header).to_owned());
    }
    let statements = statements(reader, contents, &inner)?;
    reader.need_mark("}")?;
    contents.blocks.push(Block {
        phase: (is_phase && scope.depth == 0).then_some(inner.phase),
        enclosure: Enclosure {
            span: start..reader.end(),
            head,
            statements,
        },
    });
    Ok(())
}

impl Module {
    #[inline]
    #[must_use]
    pub fn group(&self) -> &str {
        match self.phase.as_str() {
            "develop" | "author" => "dev",
            other => other,
        }
    }

    fn require(&self, editor: &mut Editor<'_>, version: &str) {
        match (&self.versioned, version.is_empty()) {
            (Some(span), true) => editor.replace(self.named.end..span.end, ""),
            (Some(span), false) => editor.replace(span.clone(), format!("'{version}'")),
            (None, true) => {}
            (None, false) => {
                editor.replace(self.named.end..self.named.end, format!(", '{version}'"));
            }
        }
    }
}

impl Cpanfile {
    pub const TEMPLATE: &str = "# List each module like this: requires 'Moo', '== 2.005005';\n";
}

impl Format for Cpanfile {
    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let dependencies = parse(text)?
            .modules
            .into_iter()
            .map(|module| {
                let need = match module.need {
                    Need::Requires => None,
                    Need::Recommends => Some("recommends".to_owned()),
                    Need::Suggests => Some("suggests".to_owned()),
                };
                Dependency {
                    group: module.group().to_owned(),
                    name: module.name,
                    requirement: module.version,
                    options: need.into_iter().chain(module.options).collect(),
                    line: module.line,
                }
            })
            .collect();
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        let contents = parse(text)?;
        let version = new.requirement.trim();
        let mut editor = Editor::new(&SYNTAX, text);
        let same: Vec<&Module> = contents
            .modules
            .iter()
            .filter(|module| module.name == new.name && module.group() == new.group)
            .collect();
        for module in &same {
            module.require(&mut editor, version);
        }
        if same.is_empty() {
            let line = if version.is_empty() {
                format!("requires '{}';", new.name)
            } else {
                format!("requires '{}', '{version}';", new.name)
            };
            let phase = match new.group {
                "dev" => "develop",
                other => other,
            };
            let shared = contents
                .blocks
                .iter()
                .rfind(|block| block.phase.as_deref() == Some(phase));
            if phase.is_empty() {
                let last = contents
                    .modules
                    .iter()
                    .rfind(|module| !module.nested && module.phase.is_empty());
                editor.insert_statement(
                    last.map(|module| &module.span),
                    contents
                        .blocks
                        .iter()
                        .map(|block| block.enclosure.head.start)
                        .min(),
                    &line,
                );
            } else if let Some(block) = shared {
                editor.insert_in_block(
                    &block.enclosure.head,
                    block.enclosure.statements.last(),
                    &line,
                );
            } else {
                editor.append(&format!("\non '{phase}' => sub {{\n    {line}\n}};"));
            }
        }
        let groups = [new.group.to_owned()];
        let change = Change::Put(new.name, version, &groups);
        checked(self, FILE, text, editor.finish(), &change)
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        keep_operator(requirement, version)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let version = requirement.trim();
        let mut editor = Editor::new(&SYNTAX, text);
        for module in named(&parse(text)?, name)? {
            module.require(&mut editor, version);
        }
        let change = Change::Require(name, version);
        checked(self, FILE, text, editor.finish(), &change)
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let mut editor = Editor::new(&SYNTAX, text);
        let contents = parse(text)?;
        let gone = named(&contents, name)?
            .into_iter()
            .map(|module| module.span.clone())
            .collect();
        let enclosures: Vec<Enclosure> = contents
            .blocks
            .iter()
            .map(|block| block.enclosure.clone())
            .collect();
        editor.remove_statements(gone, &enclosures);
        let change = Change::Remove(name);
        checked(self, FILE, text, editor.finish(), &change)
    }
}

fn named<'contents>(
    contents: &'contents Contents,
    name: &str,
) -> Result<Vec<&'contents Module>, Error> {
    let found: Vec<&Module> = contents
        .modules
        .iter()
        .filter(|module| module.name == name)
        .collect();
    if found.is_empty() {
        return Err(Error::absent(name));
    }
    Ok(found)
}
