use core::ops::Range;
use dx_manifest::{Dependency, Error, Format, Manifest, New, keep_operator};
use dx_manifest_code::{
    Change, Editor, Item, Kind, List, Nesting, Quote, Reader, Syntax, Value, checked,
};

#[cfg(test)]
mod tests;

const SYNTAX: Syntax = Syntax {
    file: "a mix.exs",
    advice: "Write each package in the `deps` list, such as `{:jason, \"1.4.4\"}`",
    line_comments: &["#"],
    block_comments: &[],
    quotes: &[
        Quote {
            mark: "\"\"\"",
            code: &["#{"],
        },
        Quote {
            mark: "\"",
            code: &["#{"],
        },
        Quote {
            mark: "'",
            code: &["#{"],
        },
    ],
    word_lists: &["~w"],
    symbol: Some(':'),
    long_brackets: false,
    sigils: true,
    pairs: &[":", "=>"],
    operators: &["=="],
    constants: &["true", "false", "nil"],
    calls: true,
    trailing_comma: false,
    indent: "  ",
};

const FILE: &str = "mix.exs";

#[derive(Clone, Copy, Debug)]
pub struct MixExs;

struct Contents {
    project: List,
    end: usize,
    dependencies: Option<Dependencies>,
}

struct Dependencies {
    list: List,
    packages: Vec<Package>,
}

struct Package {
    name: String,
    requirement: String,
    groups: Vec<String>,
    options: Vec<String>,
    line: usize,
    named: Range<usize>,
    required: Option<Range<usize>>,
}

#[derive(Default)]
struct Module<'text> {
    functions: Vec<(String, Reader<'text>)>,
    is_project: bool,
    end: usize,
}

fn parse(text: &str) -> Result<Contents, Error> {
    let mut reader = Reader::new(&SYNTAX, text)?;
    let modules = modules(&mut reader)?;
    let Some(module) = modules.into_iter().find(|module| module.is_project) else {
        return Err(Error::new("mix.exs has no module with `use Mix.Project`"));
    };
    let mut project =
        body(&module, "project").ok_or_else(|| Error::new("mix.exs has no `def project`"))?;
    let fields = project.0.fields("deps")?;
    ends(&mut project)?;
    let listed = match fields.get("deps") {
        None => None,
        Some(value) => Some(match &value.kind {
            Kind::List(list) => (list.clone(), project.0),
            Kind::Call(name, arguments) if arguments.items.is_empty() => {
                let Some(mut function) = body(&module, name) else {
                    return Err(project
                        .0
                        .error(value.line, &format!("mix.exs has no function `{name}`")));
                };
                let line = function.0.line();
                let Kind::List(list) = function.0.value()?.kind else {
                    return Err(function
                        .0
                        .error(line, &format!("`{name}` is not a plain list")));
                };
                ends(&mut function)?;
                (list, function.0)
            }
            _ => {
                let code = project.0.written(value.span.clone());
                return Err(project.0.logic(value.line, code));
            }
        }),
    };
    let dependencies = listed
        .map(|(list, source)| {
            let packages = list
                .items
                .iter()
                .map(|item| package(&source, item))
                .collect::<Result<_, Error>>()?;
            Ok(Dependencies { list, packages })
        })
        .transpose()?;
    Ok(Contents {
        project: fields,
        end: module.end,
        dependencies,
    })
}

fn modules<'text>(reader: &mut Reader<'text>) -> Result<Vec<Module<'text>>, Error> {
    let mut modules = Vec::new();
    let mut module = Module::default();
    let mut depth = 0_usize;
    while !reader.done() {
        if depth == 1 && (reader.word("def") || reader.word("defp")) {
            if let Some(name) = reader.any_word() {
                if reader.mark("(") && !reader.mark(")") {
                    depth = depth.saturating_add(1);
                } else {
                    module.functions.push((name, reader.clone()));
                }
            }
            continue;
        }
        if depth == 1 && reader.word("use") {
            module.is_project |= reader.word("Mix.Project");
            continue;
        }
        let nesting = reader.nesting();
        let start = reader.start();
        let before = reader.clone();
        if !reader.skip_closed() {
            return Err(reader.unexpected());
        }
        match nesting {
            Nesting::Opens => depth = depth.saturating_add(1),
            Nesting::Closes if depth == 0 => return Err(before.clone().unexpected()),
            Nesting::Closes => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    module.end = start;
                    modules.push(core::mem::take(&mut module));
                }
            }
            Nesting::Same => {}
        }
    }
    if depth > 0 {
        return Err(reader.unexpected());
    }
    Ok(modules)
}

fn body<'text>(module: &Module<'text>, name: &str) -> Option<(Reader<'text>, bool)> {
    let mut reader = module
        .functions
        .iter()
        .find(|(found, _)| found == name)?
        .1
        .clone();
    if reader.mark(",") {
        (reader.word("do") && reader.mark(":")).then_some((reader, false))
    } else {
        reader.word("do").then_some((reader, true))
    }
}

fn ends((reader, is_block): &mut (Reader<'_>, bool)) -> Result<(), Error> {
    if *is_block {
        reader.need_word("end")
    } else if reader.on_new_line() {
        Ok(())
    } else {
        Err(reader.unexpected())
    }
}

fn package(reader: &Reader<'_>, item: &Item) -> Result<Package, Error> {
    let refused = |value: &Value| reader.logic(value.line, reader.written(value.span.clone()));
    let mut package = Package {
        name: String::new(),
        requirement: String::new(),
        groups: Vec::new(),
        options: Vec::new(),
        line: item.value.line,
        named: item.value.span.clone(),
        required: None,
    };
    if let Some(key) = &item.key {
        let Some(requirement) = item.value.text() else {
            return Err(refused(&item.value));
        };
        package.name.clone_from(&key.text);
        requirement.clone_into(&mut package.requirement);
        package.required = Some(item.value.span.clone());
        package.groups.push(String::new());
        return Ok(package);
    }
    let Some(tuple) = item
        .value
        .list()
        .filter(|list| reader.written(list.open.clone()) == "{")
    else {
        return Err(refused(&item.value));
    };
    let mut parts = tuple.items.iter();
    match parts.next() {
        Some(Item {
            key: None,
            value:
                Value {
                    kind: Kind::Symbol(name),
                    span,
                    ..
                },
            ..
        }) => {
            package.name.clone_from(name);
            package.named = span.clone();
        }
        _ => return Err(refused(&item.value)),
    }
    let mut options = Vec::new();
    for part in parts {
        match (&part.key, &part.value.kind) {
            (Some(_), _) => options.push(part),
            (None, Kind::Text(requirement)) if package.required.is_none() && options.is_empty() => {
                package.requirement.clone_from(requirement);
                package.required = Some(part.span.clone());
            }
            (None, Kind::List(list)) if list.items.iter().all(|entry| entry.key.is_some()) => {
                options.extend(&list.items);
            }
            _ => return Err(refused(&part.value)),
        }
    }
    for option in options {
        if !is_plain(&option.value) {
            return Err(refused(&option.value));
        }
        if option.key.as_ref().is_some_and(|key| key.text == "only") {
            let Some(groups) = option.value.names() else {
                return Err(refused(&option.value));
            };
            package.groups.extend(groups.into_iter().map(str::to_owned));
        } else {
            package
                .options
                .push(reader.written(option.span.clone()).to_owned());
        }
    }
    if package.groups.is_empty() {
        package.groups.push(String::new());
    }
    package.groups.sort();
    package.groups.dedup();
    Ok(package)
}

fn is_plain(value: &Value) -> bool {
    match &value.kind {
        Kind::Call(name, arguments) => name == "Mix.env" && arguments.items.is_empty(),
        Kind::List(list) => list.items.iter().all(|item| is_plain(&item.value)),
        Kind::Pair(left, _, right) => is_plain(left) && is_plain(right),
        Kind::Text(_) | Kind::Symbol(_) | Kind::Word(_) | Kind::Words(_) => true,
    }
}

impl Package {
    fn require(&self, editor: &mut Editor<'_>, requirement: &str) {
        if let Some(span) = &self.required {
            editor.replace(span.clone(), format!("\"{requirement}\""));
        } else {
            editor.replace(
                self.named.end..self.named.end,
                format!(", \"{requirement}\""),
            );
        }
    }
}

impl Contents {
    fn packages(&self) -> &[Package] {
        self.dependencies
            .as_ref()
            .map_or(&[], |dependencies| &dependencies.packages)
    }
}

fn wanted(requirement: &str) -> &str {
    match requirement.trim() {
        "" => MixExs::ANY_VERSION,
        requirement => requirement,
    }
}

impl MixExs {
    pub const ANY_VERSION: &str = ">= 0.0.0";

    #[inline]
    #[must_use]
    pub fn names(project: &str) -> (String, String) {
        let words: Vec<String> = project
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        let joined = words.join("_");
        let app = if joined.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
            joined
        } else {
            format!("app_{joined}").trim_end_matches('_').to_owned()
        };
        let module = app.split('_').fold(String::new(), |mut module, word| {
            let (first, rest) = word.split_at(word.len().min(1));
            module.push_str(&first.to_ascii_uppercase());
            module.push_str(rest);
            module
        });
        (app, format!("{module}.MixProject"))
    }

    #[inline]
    #[must_use]
    pub fn template(project: &str) -> String {
        let (app, module) = Self::names(project);
        format!(
            r#"defmodule {module} do
  use Mix.Project

  def project do
    [
      app: :{app},
      version: "0.1.0",
      deps: deps()
    ]
  end

  defp deps do
    []
  end
end
"#
        )
    }
}

impl Format for MixExs {
    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let dependencies = parse(text)?
            .packages()
            .iter()
            .flat_map(|package| {
                package.groups.iter().map(|group| Dependency {
                    name: package.name.clone(),
                    requirement: package.requirement.clone(),
                    group: group.clone(),
                    options: package.options.clone(),
                    line: package.line,
                })
            })
            .collect();
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        let contents = parse(text)?;
        let requirement = wanted(new.requirement);
        let mut editor = Editor::new(&SYNTAX, text);
        let mut groups = vec![new.group.to_owned()];
        let same = contents
            .packages()
            .iter()
            .find(|package| package.name == new.name);
        if let Some(package) = same {
            if !package.groups.iter().any(|group| group == new.group) {
                return Err(Error {
                    line: Some(package.line),
                    message: format!(
                        "mix.exs already lists `{}`, and Mix takes a package once. Change its `only:` there, or remove it first.",
                        new.name
                    ),
                });
            }
            package.require(&mut editor, requirement);
            groups.clone_from(&package.groups);
        } else {
            let only = if new.group.is_empty() {
                String::new()
            } else {
                format!(", only: :{}", new.group)
            };
            let item = format!("{{:{}, \"{requirement}\"{only}}}", new.name);
            if let Some(dependencies) = &contents.dependencies {
                editor.insert_item(&dependencies.list, &item);
            } else {
                editor.insert_item(&contents.project, "deps: deps()");
                editor.replace(
                    contents.end..contents.end,
                    format!("\n  defp deps do\n    [\n      {item}\n    ]\n  end\n"),
                );
            }
        }
        let change = Change::Put(new.name, requirement, &groups);
        checked(self, FILE, text, editor.finish(), &change)
    }

    #[inline]
    fn requirement(&self, version: &str) -> String {
        format!("~> {version}")
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        keep_operator(requirement, version)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let requirement = wanted(requirement);
        let contents = parse(text)?;
        let mut editor = Editor::new(&SYNTAX, text);
        let mut found = false;
        for package in contents.packages() {
            if package.name == name {
                package.require(&mut editor, requirement);
                found = true;
            }
        }
        if !found {
            return Err(Error::absent(name));
        }
        let change = Change::Require(name, requirement);
        checked(self, FILE, text, editor.finish(), &change)
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let contents = parse(text)?;
        let gone: Vec<usize> = contents
            .packages()
            .iter()
            .enumerate()
            .filter(|(_, package)| package.name == name)
            .map(|(at, _)| at)
            .collect();
        let Some(dependencies) = contents.dependencies.filter(|_| !gone.is_empty()) else {
            return Err(Error::absent(name));
        };
        let mut editor = Editor::new(&SYNTAX, text);
        editor.remove_items(&dependencies.list, &gone);
        checked(self, FILE, text, editor.finish(), &Change::Remove(name))
    }
}
