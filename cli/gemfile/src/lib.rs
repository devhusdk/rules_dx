use core::ops::Range;
use dx_manifest::{Dependency, Error, Format, Manifest, New, keep_operator};
use dx_manifest_code::{Change, Editor, Enclosure, Quote, Reader, Syntax, Value, checked};

const ELSEWHERE: &str =
    "dx takes gems from rubygems.org only; depend on the Bazel target of a gem of this repository";

const ELSEWHERE_KEYS: [&str; 11] = [
    "bitbucket",
    "branch",
    "gist",
    "git",
    "github",
    "glob",
    "path",
    "ref",
    "source",
    "submodules",
    "tag",
];

const SYNTAX: Syntax = Syntax {
    file: "a Gemfile",
    advice: "Write each gem on its own line, such as `gem \"rack\", \"3.1.8\"`",
    line_comments: &["#"],
    block_comments: &[],
    quotes: &[
        Quote {
            mark: "\"",
            code: &["#{"],
        },
        Quote {
            mark: "'",
            code: &[],
        },
    ],
    word_lists: &["%w", "%i"],
    symbol: Some(':'),
    long_brackets: false,
    sigils: false,
    pairs: &["=>", ":"],
    operators: &[],
    constants: &["true", "false", "nil"],
    calls: false,
    trailing_comma: false,
    indent: "  ",
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
pub struct Gemfile;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Contents {
    pub sources: Vec<Source>,
    pub ruby: Option<Ruby>,
    pub gems: Vec<Gem>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    pub url: String,
    pub line: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Ruby {
    pub requirements: Vec<String>,
    pub options: Vec<String>,
    pub line: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Gem {
    pub name: String,
    pub requirements: Vec<String>,
    pub groups: Vec<String>,
    pub options: Vec<GemOption>,
    pub line: usize,
    pub span: Range<usize>,
    pub named: Range<usize>,
    pub required: Option<Range<usize>>,
    pub nested: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GemOption {
    pub key: String,
    pub written: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Block {
    pub group: Option<String>,
    pub enclosure: Enclosure,
}

#[derive(Clone, Debug, Default)]
struct Scope {
    groups: Vec<String>,
    options: Vec<GemOption>,
    depth: usize,
}

const DEEPEST: usize = 16;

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
    while !reader.done() && !reader.at_word("end") {
        let start = reader.start();
        statement(reader, contents, scope)?;
        spans.push(start..reader.end());
        if !reader.mark(";") && !reader.on_new_line() {
            return Err(reader.unexpected());
        }
    }
    Ok(spans)
}

fn statement(reader: &mut Reader<'_>, contents: &mut Contents, scope: &Scope) -> Result<(), Error> {
    let start = reader.start();
    let line = reader.line();
    if reader.word("gem") {
        contents.gems.push(gem(reader, scope, start, line)?);
        return Ok(());
    }
    if reader.word("ruby") {
        let mut ruby = Ruby {
            requirements: Vec::new(),
            options: Vec::new(),
            line,
        };
        for item in reader.arguments()?.items {
            match (&item.key, item.value.names()) {
                (None, Some(names)) => ruby
                    .requirements
                    .extend(names.into_iter().map(str::to_owned)),
                _ => ruby.options.push(reader.written(item.span).to_owned()),
            }
        }
        contents.ruby = Some(ruby);
        return Ok(());
    }
    for kind in ["source", "group", "platforms", "platform"] {
        if reader.word(kind) {
            return block(reader, contents, scope, kind, start, line);
        }
    }
    for from in ["git", "github", "path"] {
        if reader.word(from) {
            return Err(reader.error(
                line,
                &format!("`{from}` takes gems from elsewhere, and {ELSEWHERE}"),
            ));
        }
    }
    for loads in ["gemspec", "eval_gemfile"] {
        if reader.word(loads) {
            return Err(reader.error(
                line,
                &format!("`{loads}` loads another file, and dx reads only the Gemfile"),
            ));
        }
    }
    Err(reader.unexpected())
}

fn block(
    reader: &mut Reader<'_>,
    contents: &mut Contents,
    scope: &Scope,
    kind: &'static str,
    start: usize,
    line: usize,
) -> Result<(), Error> {
    let arguments = reader.arguments()?;
    let header = reader.written(start..reader.end()).to_owned();
    if !reader.word("do") {
        let url = arguments.items.first().and_then(|item| item.value.text());
        let (true, Some(url)) = (kind == "source" && arguments.items.len() == 1, url) else {
            return Err(reader.unexpected());
        };
        contents.sources.push(Source {
            url: url.to_owned(),
            line,
        });
        return Ok(());
    }
    if kind == "source" {
        return Err(reader.error(
            line,
            &format!("a `source` block takes gems from elsewhere, and {ELSEWHERE}"),
        ));
    }
    let mut inner = scope.clone();
    inner.depth = inner.depth.saturating_add(1);
    if inner.depth > DEEPEST {
        return Err(reader.error(line, "the blocks are nested too deep"));
    }
    if kind == "group" {
        for item in arguments.items.iter().filter(|item| item.key.is_none()) {
            inner.groups.extend(names(reader, &item.value)?);
        }
    } else {
        inner.options.push(GemOption {
            key: kind.to_owned(),
            written: header,
        });
    }
    let own = arguments.items.len() == 1 && kind == "group" && scope.depth == 0;
    let head = start..reader.end();
    let statements = statements(reader, contents, &inner)?;
    reader.need_word("end")?;
    contents.blocks.push(Block {
        group: inner
            .groups
            .first()
            .filter(|_| own && inner.groups.len() == 1)
            .cloned(),
        enclosure: Enclosure {
            span: start..reader.end(),
            head,
            statements,
        },
    });
    Ok(())
}

fn names(reader: &Reader<'_>, value: &Value) -> Result<Vec<String>, Error> {
    value.names().map_or_else(
        || Err(reader.logic(value.line, reader.written(value.span.clone()))),
        |names| Ok(names.into_iter().map(str::to_owned).collect()),
    )
}

fn gem(reader: &mut Reader<'_>, scope: &Scope, start: usize, line: usize) -> Result<Gem, Error> {
    let arguments = reader.arguments()?;
    let mut items = arguments.items.into_iter();
    let Some((name, named)) = items
        .next()
        .filter(|item| item.key.is_none())
        .and_then(|item| Some((item.value.text()?.to_owned(), item.value.span)))
    else {
        return Err(reader.error(line, "`gem` has no name"));
    };
    let mut gem = Gem {
        name,
        requirements: Vec::new(),
        groups: scope.groups.clone(),
        options: scope.options.clone(),
        line,
        span: start..reader.end(),
        named,
        required: None,
        nested: scope.depth > 0,
    };
    for item in items {
        let Some(key) = item.key else {
            let list = item.value.list();
            if list.is_some_and(|list| list.items.iter().any(|entry| entry.key.is_some())) {
                return Err(reader.logic(item.value.line, reader.written(item.span)));
            }
            gem.requirements.extend(names(reader, &item.value)?);
            let from = gem.required.map_or(item.span.start, |span| span.start);
            gem.required = Some(from..item.span.end);
            continue;
        };
        if matches!(key.text.as_str(), "group" | "groups") {
            gem.groups.extend(names(reader, &item.value)?);
        } else if matches!(key.text.as_str(), "require" | "platforms" | "platform") {
            gem.options.push(GemOption {
                key: key.text,
                written: reader.written(item.span).to_owned(),
            });
        } else {
            return Err(reader.error(line, &unread(&gem.name, &key.text)));
        }
    }
    Ok(gem)
}

fn unread(name: &str, key: &str) -> String {
    if ELSEWHERE_KEYS.contains(&key) {
        format!("`gem \"{name}\"` takes `{key}:`, and {ELSEWHERE}")
    } else {
        format!(
            "`gem \"{name}\"` takes `{key}:`, which dx does not read; keep only `require:`, `platforms:` and `group:`"
        )
    }
}

fn shared(group: &str) -> String {
    match group {
        "development" => "dev".to_owned(),
        "default" => String::new(),
        other => other.to_owned(),
    }
}

impl Gem {
    #[inline]
    #[must_use]
    pub fn shared_groups(&self) -> Vec<String> {
        if self.groups.is_empty() {
            return vec![String::new()];
        }
        let mut groups: Vec<String> = self.groups.iter().map(|group| shared(group)).collect();
        groups.sort();
        groups.dedup();
        groups
    }

    fn require(&self, editor: &mut Editor<'_>, text: &str, requirement: &str) {
        let quote = text
            .get(self.named.start..)
            .and_then(|named| named.chars().next())
            .unwrap_or('"');
        let written = quoted(requirement, quote);
        match (&self.required, written.is_empty()) {
            (Some(span), true) => editor.replace(self.named.end..span.end, ""),
            (Some(span), false) => editor.replace(span.clone(), written),
            (None, true) => {}
            (None, false) => {
                editor.replace(self.named.end..self.named.end, format!(", {written}"));
            }
        }
    }
}

fn quoted(requirement: &str, quote: char) -> String {
    requirement
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| format!("{quote}{part}{quote}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn normal(requirement: &str) -> String {
    requirement
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

impl Gemfile {
    pub const TEMPLATE: &str = "source \"https://rubygems.org\"\n";
}

impl Format for Gemfile {
    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let mut dependencies = Vec::new();
        for gem in parse(text)?.gems {
            for group in gem.shared_groups() {
                dependencies.push(Dependency {
                    name: gem.name.clone(),
                    requirement: gem.requirements.join(", "),
                    group,
                    options: gem
                        .options
                        .iter()
                        .map(|option| option.written.clone())
                        .collect(),
                    line: gem.line,
                });
            }
        }
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        let contents = parse(text)?;
        let mut editor = Editor::new(&SYNTAX, text);
        let requirement = normal(new.requirement);
        let same = contents.gems.iter().find(|gem| {
            gem.name == new.name && gem.shared_groups().iter().any(|group| group == new.group)
        });
        let groups = if let Some(gem) = same {
            gem.require(&mut editor, text, &requirement);
            gem.shared_groups()
        } else {
            let mut line = format!("gem \"{}\"", new.name);
            if !requirement.is_empty() {
                line = format!("{line}, {}", quoted(&requirement, '"'));
            }
            let group = match new.group {
                "dev" => "development",
                other => other,
            };
            if group.is_empty() {
                let last = contents.gems.iter().rfind(|gem| !gem.nested);
                editor.insert_statement(
                    last.map(|gem| &gem.span),
                    contents
                        .blocks
                        .iter()
                        .map(|block| block.enclosure.head.start)
                        .min(),
                    &line,
                );
            } else if let Some(block) = contents
                .blocks
                .iter()
                .rfind(|block| block.group.as_deref() == Some(group))
            {
                editor.insert_in_block(
                    &block.enclosure.head,
                    block.enclosure.statements.last(),
                    &line,
                );
            } else {
                editor.append(&format!("\ngroup :{group} do\n  {line}\nend"));
            }
            vec![new.group.to_owned()]
        };
        checked(
            self,
            "the Gemfile",
            text,
            editor.finish(),
            &Change::Put(new.name, &requirement, &groups),
        )
    }

    #[inline]
    fn requirement(&self, version: &str) -> String {
        let kept: Vec<&str> = version.split('.').take(2).collect();
        format!("~> {}", kept.join("."))
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        keep_operator(requirement, version)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let requirement = normal(requirement);
        let mut editor = Editor::new(&SYNTAX, text);
        for gem in named(&parse(text)?, name)? {
            gem.require(&mut editor, text, &requirement);
        }
        checked(
            self,
            "the Gemfile",
            text,
            editor.finish(),
            &Change::Require(name, &requirement),
        )
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let mut editor = Editor::new(&SYNTAX, text);
        let contents = parse(text)?;
        let gone = named(&contents, name)?
            .into_iter()
            .map(|gem| gem.span.clone())
            .collect();
        let enclosures: Vec<Enclosure> = contents
            .blocks
            .iter()
            .map(|block| block.enclosure.clone())
            .collect();
        editor.remove_statements(gone, &enclosures);
        checked(
            self,
            "the Gemfile",
            text,
            editor.finish(),
            &Change::Remove(name),
        )
    }
}

fn named<'contents>(
    contents: &'contents Contents,
    name: &str,
) -> Result<Vec<&'contents Gem>, Error> {
    let found: Vec<&Gem> = contents
        .gems
        .iter()
        .filter(|gem| gem.name == name)
        .collect();
    if found.is_empty() {
        return Err(Error::absent(name));
    }
    Ok(found)
}
