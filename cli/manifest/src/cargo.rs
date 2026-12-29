use crate::list::{like_original, line_end, line_of, line_start, replace};
use crate::{DEV, Dependency, Error, Format, Manifest, NORMAL, New, keep_one_of};
use core::ops::Range;
use toml_edit::{Document, DocumentMut, Item, Key, TableLike, Value};

#[derive(Clone, Copy, Debug)]
pub struct CargoToml;

const KINDS: [(&str, &str); 3] = [
    (NORMAL, "dependencies"),
    (DEV, "dev-dependencies"),
    ("build", "build-dependencies"),
];
const WORKSPACE: &str = "workspace";

struct Section {
    group: &'static str,
    path: Vec<String>,
    target: Option<String>,
}

enum Shape {
    GitOrPath,
    NoVersion,
    Registry,
    Workspace,
}

impl Format for CargoToml {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        sectioned(text)?;
        let mut doc = editable(text)?;
        let path = path_of(new.group)?;
        if new.group != WORKSPACE && doc.contains_key(WORKSPACE) && !doc.contains_key("package") {
            return Err(Error::new(
                "it is a workspace root with no package; run dx add in a member folder, such as `cd app`, or use --group=workspace",
            ));
        }
        if let Some(table) = table_mut(&mut doc, &path)
            && table.contains_key(new.name)
        {
            set_version(table, new.name, new.requirement)?;
            return Ok(like_original(text, &doc.to_string()));
        }
        let mut item = doc.as_item_mut();
        for (depth, key) in path.iter().enumerate() {
            let parent = item
                .as_table_mut()
                .ok_or_else(|| Error::new(format!("[{}] is not a table", path.join("."))))?;
            let is_leaf = depth.saturating_add(1) == path.len();
            item = parent.entry(key).or_insert_with(|| {
                let mut table = toml_edit::Table::new();
                table.set_implicit(!is_leaf);
                Item::Table(table)
            });
        }
        let table = item
            .as_table_mut()
            .ok_or_else(|| Error::new(format!("[{}] is not a table", path.join("."))))?;
        let keys: Vec<String> = table.iter().map(|(key, _)| key.to_owned()).collect();
        drop(table.insert(new.name, toml_edit::value(new.requirement)));
        if keys.is_sorted() && !keys.is_empty() {
            table.sort_values();
        }
        let out = like_original(text, &doc.to_string());
        let mut parsed = editable(&out)?;
        let kept = table_mut(&mut parsed, &path)
            .and_then(|section| section.get(new.name))
            .and_then(Item::as_str)
            == Some(new.requirement);
        if kept {
            Ok(out)
        } else {
            Err(Error::new("edit did not round-trip"))
        }
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        if requirement.is_empty() {
            return Some(version.to_owned());
        }
        keep_one_of(&["", "=", "^", "~", ">="], requirement, version)
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        sectioned(text)?;
        let doc = parsed(text)?;
        let mut dependencies = Vec::new();
        for section in sections(&doc) {
            let Some(table) = table_at(&doc, &section.path) else {
                continue;
            };
            for (name, item) in table {
                let line = table
                    .key(name)
                    .and_then(Key::span)
                    .map_or(1, |span| line_of(text, span.start));
                let fields = item.as_table_like();
                let mut options: Vec<String> = fields
                    .into_iter()
                    .flat_map(TableLike::iter)
                    .filter(|(key, _)| *key != "version")
                    .map(|(key, value)| format!("{key} = {}", value.to_string().trim()))
                    .collect();
                options.extend(
                    section
                        .target
                        .as_ref()
                        .map(|target| format!("target = {target}")),
                );
                dependencies.push(Dependency {
                    group: section.group.to_owned(),
                    line,
                    name: name.to_owned(),
                    options,
                    requirement: item
                        .as_str()
                        .or_else(|| fields?.get("version")?.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                });
            }
        }
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        sectioned(text)?;
        let doc = parsed(text)?;
        let mut lines = Vec::new();
        for section in sections(&doc) {
            let Some(table) = table_at(&doc, &section.path) else {
                continue;
            };
            if let (Some(key), Some(item)) = (table.key(name), table.get(name)) {
                spans(key, item, &mut lines);
            }
        }
        if lines.is_empty() {
            return Err(Error::absent(name));
        }
        lines.sort_by_key(|span| core::cmp::Reverse(span.start));
        let mut out = text.to_owned();
        for span in lines {
            let start = line_start(&out, span.start)?;
            let end = line_end(&out, span.end)?;
            out = replace(&out, start..end, "")?;
        }
        if self.declares(&out, name)? {
            return Err(Error::new(format!("cannot remove {name:?} from its table")));
        }
        if let Some(feature) = feature_naming(parsed(&out)?.as_table(), name) {
            return Err(Error::new(format!(
                "the feature {feature:?} still names {name:?}; remove it from [features] first"
            )));
        }
        Ok(out)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        sectioned(text)?;
        let mut doc = editable(text)?;
        let mut done = false;
        let mut refused = None;
        for section in sections(&doc) {
            let Some(table) = table_mut(&mut doc, &section.path) else {
                continue;
            };
            if table.contains_key(name) {
                match set_version(table, name, requirement) {
                    Ok(()) => done = true,
                    Err(error) => refused = refused.or(Some(error)),
                }
            }
        }
        if done {
            Ok(like_original(text, &doc.to_string()))
        } else {
            Err(refused.unwrap_or_else(|| Error::absent(name)))
        }
    }
}

pub(crate) fn editable(text: &str) -> Result<DocumentMut, Error> {
    text.parse().map_err(|error| invalid(text, &error))
}

pub(crate) fn invalid(text: &str, error: &toml_edit::TomlError) -> Error {
    let message = format!("manifest is not valid TOML: {}", error.message());
    match error.span() {
        Some(span) => Error::at(line_of(text, span.start), message),
        None => Error::new(message),
    }
}

pub(crate) fn parsed(text: &str) -> Result<Document<&str>, Error> {
    Document::parse(text).map_err(|error| invalid(text, &error))
}

fn sectioned(text: &str) -> Result<(), Error> {
    let doc = parsed(text)?;
    for section in sections(&doc) {
        let mut table: &dyn TableLike = doc.as_table();
        for key in &section.path {
            let Some(item) = table.get(key) else {
                break;
            };
            if item.is_inline_table() {
                let name = section.path.join(".");
                let message = format!(
                    "{key:?} is an inline table, which dx cannot edit; write a [{name}] section instead"
                );
                return Err(match item.span() {
                    Some(span) => Error::at(line_of(text, span.start), message),
                    None => Error::new(message),
                });
            }
            let Some(next) = item.as_table_like() else {
                break;
            };
            table = next;
        }
    }
    Ok(())
}

fn path_of(group: &str) -> Result<Vec<String>, Error> {
    if group == WORKSPACE {
        return Ok(vec![WORKSPACE.to_owned(), "dependencies".to_owned()]);
    }
    KINDS
        .iter()
        .find(|(name, _)| *name == group)
        .map(|(_, key)| vec![(*key).to_owned()])
        .ok_or_else(|| {
            Error::new(format!(
                "Cargo.toml has no group {group:?}; use one of: dev, build, workspace"
            ))
        })
}

fn sections(root: &toml_edit::Table) -> Vec<Section> {
    let mut found: Vec<Section> = KINDS
        .iter()
        .map(|(group, key)| Section {
            group,
            path: vec![(*key).to_owned()],
            target: None,
        })
        .collect();
    found.push(Section {
        group: WORKSPACE,
        path: vec![WORKSPACE.to_owned(), "dependencies".to_owned()],
        target: None,
    });
    let targets = root.get("target").and_then(Item::as_table);
    for (target, _) in targets.into_iter().flat_map(toml_edit::Table::iter) {
        found.extend(KINDS.iter().map(|(group, key)| Section {
            group,
            path: vec!["target".to_owned(), target.to_owned(), (*key).to_owned()],
            target: Some(target.to_owned()),
        }));
    }
    found
}

fn feature_naming<'a>(root: &'a toml_edit::Table, name: &str) -> Option<&'a str> {
    let features = root.get("features")?.as_table_like()?;
    let is_feature = features.contains_key(name);
    let names = |value: &Value| {
        value.as_str().is_some_and(|value| {
            let (target, is_member) = match value.split_once('/') {
                Some((target, _)) => (target.trim_end_matches('?'), true),
                None => (value, false),
            };
            target.strip_prefix("dep:") == Some(name)
                || (target == name && (is_member || !is_feature))
        })
    };
    features
        .iter()
        .find(|(_, values)| {
            values
                .as_array()
                .is_some_and(|values| values.iter().any(names))
        })
        .map(|(feature, _)| feature)
}

fn set_version(table: &mut toml_edit::Table, name: &str, new: &str) -> Result<(), Error> {
    let refuse = |why: &str| Err(Error::new(format!("{name:?} {why}")));
    let Some(item) = table.get_mut(name) else {
        return Err(Error::absent(name));
    };
    match shape(item) {
        Shape::GitOrPath => return refuse("is a git or path dependency, so it has no version"),
        Shape::NoVersion => return refuse("has no version to change"),
        Shape::Workspace => {
            return refuse("inherits the workspace version; change it in the workspace manifest");
        }
        Shape::Registry => {}
    }
    let version = if item.is_str() {
        Some(item)
    } else {
        item.get_mut("version")
    };
    let Some(value) = version.and_then(Item::as_value_mut) else {
        return refuse("has no version to change");
    };
    let decor = value.decor().clone();
    *value = Value::from(new);
    *value.decor_mut() = decor;
    Ok(())
}

fn shape(item: &Item) -> Shape {
    if item.is_str() {
        return Shape::Registry;
    }
    let Some(fields) = item.as_table_like() else {
        return Shape::NoVersion;
    };
    if fields.contains_key("git") || fields.contains_key("path") {
        Shape::GitOrPath
    } else if fields.get(WORKSPACE).and_then(Item::as_bool) == Some(true) {
        Shape::Workspace
    } else if fields.get("version").is_some_and(Item::is_str) {
        Shape::Registry
    } else {
        Shape::NoVersion
    }
}

pub(crate) fn spans(key: &Key, item: &Item, found: &mut Vec<Range<usize>>) {
    if let Item::Table(table) = item {
        if !table.is_dotted() {
            found.extend(table.span());
        }
        for (name, child) in table {
            if let Some(child_key) = table.key(name) {
                spans(child_key, child, found);
            }
        }
        return;
    }
    if let (Some(name), Some(value)) = (key.span(), item.span()) {
        found.push(name.start..value.end);
    }
}

fn table_at<'a>(root: &'a toml_edit::Table, path: &[String]) -> Option<&'a toml_edit::Table> {
    let mut table = root;
    for key in path {
        table = table.get(key)?.as_table()?;
    }
    Some(table)
}

fn table_mut<'a>(doc: &'a mut DocumentMut, path: &[String]) -> Option<&'a mut toml_edit::Table> {
    let mut table = doc.as_table_mut();
    for key in path {
        table = table.get_mut(key)?.as_table_mut()?;
    }
    Some(table)
}
