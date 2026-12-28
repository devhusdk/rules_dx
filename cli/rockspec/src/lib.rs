use core::ops::Range;
use dx_manifest::{Dependency, Error, Format, Manifest, New, keep_operator};
use dx_manifest_code::{Change, Editor, Item, List, Quote, Reader, Syntax, Value, checked};

#[cfg(test)]
mod tests;

const SYNTAX: Syntax = Syntax {
    file: "a rockspec",
    advice: "Write every field as a plain value, and each rock in the `dependencies` table, such as `\"lpeg >= 1.0\"`",
    line_comments: &["--"],
    block_comments: &[("--[[", "]]")],
    quotes: &[
        Quote {
            mark: "\"",
            code: &[],
        },
        Quote {
            mark: "'",
            code: &[],
        },
    ],
    word_lists: &[],
    symbol: None,
    long_brackets: true,
    sigils: false,
    pairs: &["="],
    operators: &[],
    constants: &["true", "false", "nil"],
    calls: false,
    trailing_comma: true,
    indent: "  ",
};

const FILE: &str = "the rockspec";
const INTERPRETER: &str = "lua";
const TABLES: &[(&str, &str)] = &[
    ("dependencies", ""),
    ("build_dependencies", "build"),
    ("test_dependencies", "dev"),
];

#[derive(Clone, Copy, Debug)]
pub struct Rockspec;

struct Table {
    group: &'static str,
    platform: Option<String>,
    list: List,
}

struct Rock {
    name: String,
    requirement: String,
    line: usize,
    span: Range<usize>,
    quote: char,
    at: usize,
}

struct Contents {
    tables: Vec<(Table, Vec<Rock>)>,
    grouped: bool,
}

impl Contents {
    fn rocks(&self) -> impl Iterator<Item = (&Table, &Rock)> {
        self.tables
            .iter()
            .flat_map(|(table, rocks)| rocks.iter().map(move |rock| (table, rock)))
    }
}

fn parse(text: &str) -> Result<Contents, Error> {
    let mut reader = Reader::new(&SYNTAX, text)?;
    let mut fields: Vec<(String, Value)> = Vec::new();
    while !reader.done() {
        let line = reader.line();
        let Some(name) = reader.any_word() else {
            return Err(reader.unexpected());
        };
        if name.contains(['.', ':']) || !reader.mark("=") {
            return Err(reader.logic(line, &name));
        }
        if fields.iter().any(|(found, _)| *found == name) {
            return Err(reader.error(line, &format!("`{name}` is set a second time")));
        }
        fields.push((name, reader.value()?));
        let _ended = reader.mark(";");
    }
    let mut tables = Vec::new();
    for (field, group) in TABLES {
        let Some((_, value)) = fields.iter().find(|(name, _)| name == field) else {
            continue;
        };
        for table in tables_in(&reader, group, value)? {
            let rocks = rocks(&reader, &table)?;
            tables.push((table, rocks));
        }
    }
    let format = fields.iter().find(|(name, _)| name == "rockspec_format");
    Ok(Contents {
        tables,
        grouped: format
            .and_then(|(_, value)| value.text())
            .is_some_and(|format| !matches!(format, "1.0" | "1.1")),
    })
}

fn listed<'value>(reader: &Reader<'_>, value: &'value Value) -> Result<&'value List, Error> {
    value
        .list()
        .ok_or_else(|| reader.logic(value.line, reader.written(value.span.clone())))
}

fn tables_in(reader: &Reader<'_>, group: &'static str, value: &Value) -> Result<Vec<Table>, Error> {
    let list = listed(reader, value)?;
    let mut tables = vec![Table {
        group,
        platform: None,
        list: list.clone(),
    }];
    if let Some(platforms) = list.get("platforms") {
        for platform in &listed(reader, platforms)?.items {
            let Some(key) = &platform.key else {
                let code = reader.written(platform.value.span.clone());
                return Err(reader.logic(platform.value.line, code));
            };
            tables.push(Table {
                group,
                platform: Some(key.text.clone()),
                list: listed(reader, &platform.value)?.clone(),
            });
        }
    }
    Ok(tables)
}

fn rocks(reader: &Reader<'_>, table: &Table) -> Result<Vec<Rock>, Error> {
    let mut rocks = Vec::new();
    for (at, Item { key, value, .. }) in table.list.items.iter().enumerate() {
        if table.platform.is_none() && key.as_ref().is_some_and(|key| key.text == "platforms") {
            continue;
        }
        let (None, Some(written)) = (key, value.text()) else {
            return Err(reader.logic(value.line, reader.written(value.span.clone())));
        };
        let written = written.trim();
        let end = written
            .find(|ch: char| !ch.is_ascii_alphanumeric() && !"-_./".contains(ch))
            .unwrap_or(written.len());
        let (name, requirement) = written.split_at(end);
        if name.is_empty() {
            return Err(reader.error(value.line, &format!("`{written}` names no rock")));
        }
        if name == INTERPRETER {
            continue;
        }
        rocks.push(Rock {
            name: name.to_owned(),
            requirement: requirement.trim().to_owned(),
            line: value.line,
            span: value.span.clone(),
            quote: if reader.written(value.span.clone()).starts_with('\'') {
                '\''
            } else {
                '"'
            },
            at,
        });
    }
    Ok(rocks)
}

fn entry(name: &str, requirement: &str, quote: char) -> String {
    let gap = if requirement.is_empty() { "" } else { " " };
    format!("{quote}{name}{gap}{requirement}{quote}")
}

impl Rockspec {
    #[inline]
    #[must_use]
    pub fn template(project: &str) -> String {
        let words: Vec<String> = project
            .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        let name = if words.is_empty() {
            "app".to_owned()
        } else {
            words.join("-")
        };
        format!(
            r#"rockspec_format = "3.0"
package = "{name}"
version = "dev-1"
source = {{
  url = ".",
}}
dependencies = {{
  "lua >= 5.1",
}}
"#
        )
    }
}

impl Format for Rockspec {
    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        keep_operator(requirement, version)
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let dependencies = parse(text)?
            .rocks()
            .map(|(table, rock)| Dependency {
                name: rock.name.clone(),
                requirement: rock.requirement.clone(),
                group: table.group.to_owned(),
                options: table
                    .platform
                    .iter()
                    .map(|platform| format!("platforms = {platform}"))
                    .collect(),
                line: rock.line,
            })
            .collect();
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        let contents = parse(text)?;
        let Some((field, _)) = TABLES.iter().find(|(_, group)| *group == new.group) else {
            return Err(Error::new(format!(
                "a rockspec has no group `{}`. Use `dev`, `build` or no group.",
                new.group
            )));
        };
        if !new.group.is_empty() && !contents.grouped {
            return Err(Error::new(format!(
                "`{field}` needs `rockspec_format = \"3.0\"`. Add that line to the top of the rockspec first."
            )));
        }
        let requirement = new.requirement.trim();
        let mut editor = Editor::new(&SYNTAX, text);
        let mut found = false;
        for (table, rock) in contents.rocks() {
            if table.group == new.group && rock.name == new.name {
                editor.replace(
                    rock.span.clone(),
                    entry(&rock.name, requirement, rock.quote),
                );
                found = true;
            }
        }
        if !found {
            let item = entry(new.name, requirement, '"');
            let table = contents
                .tables
                .iter()
                .find(|(table, _)| table.group == new.group && table.platform.is_none());
            if let Some((table, _)) = table {
                editor.insert_item(&table.list, &item);
            } else {
                editor.append(&format!("\n{field} = {{\n  {item},\n}}"));
            }
        }
        let groups = [new.group.to_owned()];
        let change = Change::Put(new.name, requirement, &groups);
        checked(self, FILE, text, editor.finish(), &change)
    }

    #[inline]
    fn requirement(&self, version: &str) -> String {
        format!(">= {version}")
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let contents = parse(text)?;
        let requirement = requirement.trim();
        let mut editor = Editor::new(&SYNTAX, text);
        let mut found = false;
        for (_, rock) in contents.rocks() {
            if rock.name == name {
                editor.replace(rock.span.clone(), entry(name, requirement, rock.quote));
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
        let mut editor = Editor::new(&SYNTAX, text);
        let mut found = false;
        for (table, rocks) in &contents.tables {
            let gone: Vec<usize> = rocks
                .iter()
                .filter(|rock| rock.name == name)
                .map(|rock| rock.at)
                .collect();
            if !gone.is_empty() {
                editor.remove_items(&table.list, &gone);
                found = true;
            }
        }
        if !found {
            return Err(Error::absent(name));
        }
        checked(self, FILE, text, editor.finish(), &Change::Remove(name))
    }
}
