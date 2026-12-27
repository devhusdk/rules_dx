use crate::MANIFEST;
use crate::merge::Merged;
use alloc::collections::BTreeMap;
use dx_code_manifests::Content;
use dx_import::code::{self, Package};
use dx_import::{Request, Unmoved};
use dx_lock::Error;
use dx_manifest::Pyproject;
use std::fs;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TomlError, value};

const EXTRA: &str = "extra:";
const LISTING_TOOLS: [&str; 2] = ["pdm", "poetry"];
const NAMELESS: &str = "workspace";
const UNVERSIONED: &str = "0.0.0";

fn read(request: &Request, file: &str) -> Result<DocumentMut, Error> {
    let failed = |reason: String| Error::new(format!("{file}: {reason}"));
    fs::read_to_string(request.root.join(file))
        .map_err(|error| failed(error.to_string()))?
        .parse()
        .map_err(|error: TomlError| failed(error.to_string()))
}

fn tools(doc: &DocumentMut) -> impl Iterator<Item = &str> {
    doc.get("tool")
        .and_then(Item::as_table_like)
        .into_iter()
        .flat_map(|tools| tools.iter().map(|(name, _)| name))
}

pub(crate) fn has_only_settings(request: &Request, file: &str) -> bool {
    fs::read(request.root.join(file))
        .is_ok_and(|bytes| dx_code_manifests::content("uv", &bytes) == Content::Settings)
}

pub(crate) fn names_listing_tool(request: &Request, file: &str) -> bool {
    read(request, file).is_ok_and(|doc| tools(&doc).any(|name| LISTING_TOOLS.contains(&name)))
}

pub(crate) fn settings_left(request: &Request, file: &str) -> Option<Unmoved> {
    let doc = read(request, file).ok().filter(|_| file != MANIFEST)?;
    let left: Vec<String> = tools(&doc)
        .filter(|name| !LISTING_TOOLS.contains(name))
        .map(|name| format!("[tool.{name}]"))
        .collect();
    (!left.is_empty()).then(|| Unmoved {
        file: file.to_owned(),
        line: None,
        next: format!("copy them to {MANIFEST} at the root if you still need them"),
        what: format!("the settings {}", left.join(", ")),
    })
}

pub(crate) fn base(request: &Request) -> Result<DocumentMut, Error> {
    if !request.files.iter().any(|file| file == MANIFEST) {
        return Ok(DocumentMut::new());
    }
    let mut doc = read(request, MANIFEST)?;
    let _build = doc.remove("build-system");
    let _groups = doc.remove("dependency-groups");
    if let Some(tools) = doc.get_mut("tool").and_then(Item::as_table_like_mut) {
        for name in LISTING_TOOLS {
            let _tool = tools.remove(name);
        }
        if tools.is_empty() {
            let _empty = doc.remove("tool");
        }
    }
    if let Some(project) = doc.get_mut("project").and_then(Item::as_table_like_mut) {
        for key in ["dependencies", "dynamic", "optional-dependencies"] {
            let _field = project.remove(key);
        }
    }
    Ok(doc)
}

fn line(package: &Package) -> String {
    let options = if package.options.is_empty() {
        String::new()
    } else {
        format!("[{}]", package.options.join(","))
    };
    let when = match package.when.as_str() {
        "" => String::new(),
        when => format!(" ; {when}"),
    };
    format!("{}{options}{}{when}", package.name, package.requirement)
}

fn list(lines: impl IntoIterator<Item = String>) -> Item {
    let mut array = Array::new();
    for line in lines {
        array.push(line);
    }
    for entry in array.iter_mut() {
        entry.decor_mut().set_prefix("\n    ");
    }
    if !array.is_empty() {
        array.set_trailing("\n");
        array.set_trailing_comma(true);
    }
    value(array)
}

fn table_in<'doc>(parent: &'doc mut Table, name: &str) -> Result<&'doc mut Table, Error> {
    parent
        .entry(name)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| Error::new(format!("{MANIFEST}: [{name}] is not a table")))
}

fn default_to(table: &mut Table, key: &str, text: &str) {
    let _kept = table.entry(key).or_insert_with(|| value(text));
}

pub(crate) fn text(mut doc: DocumentMut, merged: &Merged) -> Result<String, Error> {
    let mut groups: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for package in &merged.packages {
        if package.groups.is_empty() {
            groups.entry("").or_default().push(line(package));
        }
        for group in &package.groups {
            groups.entry(group).or_default().push(line(package));
        }
    }
    let project = table_in(&mut doc, "project")?;
    let root = merged.names.iter().find(|(_, file)| !file.contains('/'));
    default_to(
        project,
        "name",
        root.map_or(NAMELESS, |(name, _)| name.as_str()),
    );
    default_to(project, "version", UNVERSIONED);
    let _python = project.insert("requires-python", value(merged.python_range()));
    let main = groups.remove("").unwrap_or_default();
    let _dependencies = project.insert("dependencies", list(main));
    for (group, lines) in groups {
        let (table, name) = match group.strip_prefix(EXTRA) {
            Some(extra) => (
                table_in(table_in(&mut doc, "project")?, "optional-dependencies")?,
                extra,
            ),
            None => (table_in(&mut doc, "dependency-groups")?, group),
        };
        let _group = table.insert(name, list(lines));
    }
    if !merged.constraints.is_empty() || !merged.indexes.is_empty() || !merged.conflicts.is_empty()
    {
        let tool = table_in(&mut doc, "tool")?;
        tool.set_implicit(true);
        let settings = table_in(tool, "uv")?;
        settings.set_implicit(true);
        uv(settings, merged)?;
        if !merged.conflicts.is_empty() {
            let dx = table_in(tool, "dx")?;
            dx.set_implicit(true);
            let owners = table_in(dx, "dep-group-folders")?;
            for (name, folders) in &merged.conflicts {
                let _folders = owners.insert(name, value(Array::from_iter(folders)));
            }
        }
    }
    code::checked(&Pyproject, doc.to_string().trim_start().to_owned())
}

fn uv(uv: &mut Table, merged: &Merged) -> Result<(), Error> {
    if !merged.constraints.is_empty() {
        let _constraints = uv.insert(
            "constraint-dependencies",
            list(merged.constraints.iter().cloned()),
        );
    }
    if !merged.conflicts.is_empty() {
        let mut groups = Array::new();
        for (name, _) in &merged.conflicts {
            let mut group = InlineTable::new();
            let _name = group.insert("group", name.as_str().into());
            groups.push(group);
        }
        let _conflicts = uv.insert("conflicts", value(Array::from_iter([groups])));
    }
    let sources: Vec<(&String, &String)> = merged
        .sources
        .iter()
        .filter(|(name, index)| {
            merged.indexes.contains_key(*index)
                && merged.packages.iter().any(|package| package.name == **name)
        })
        .collect();
    if !sources.is_empty() {
        let table = table_in(uv, "sources")?;
        for (name, index) in sources {
            let mut source = InlineTable::new();
            let _index = source.insert("index", index.as_str().into());
            let _source = table.insert(name, value(source));
        }
    }
    if !merged.indexes.is_empty() {
        let mut indexes = ArrayOfTables::new();
        for (name, index) in &merged.indexes {
            let mut table = Table::new();
            let _name = table.insert("name", value(name));
            let _url = table.insert("url", value(&index.url));
            if merged.default_index.as_ref() == Some(name) {
                let _default = table.insert("default", value(true));
            } else if index.explicit {
                let _explicit = table.insert("explicit", value(true));
            }
            indexes.push(table);
        }
        let _indexes = uv.insert("index", Item::ArrayOfTables(indexes));
    }
    Ok(())
}
