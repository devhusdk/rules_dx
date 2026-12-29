use crate::cargo::{editable, parsed, spans};
use crate::list::like_original;
use crate::list::{cut, line_end, line_of, line_start, replace};
use crate::{Dependency, Error, Format, Manifest, NORMAL, New};
use alloc::collections::BTreeSet;
use core::ops::Range;
use toml_edit::{Array, DocumentMut, InlineTable, Item, Key, Table, TableLike, Value};

#[derive(Clone, Copy, Debug)]
pub struct VersionCatalog;

const BUNDLES: &str = "bundles";
const EXCLUDED: &str = "excluded_artifacts";
const LIBRARIES: &str = "libraries";
const VERSION: &str = "version";
const VERSIONS: &str = "versions";
const IDENTITY: [&str; 4] = ["module", "group", "name", VERSION];
const RESERVED: [&str; 6] = [
    "bundles",
    "class",
    "convention",
    "extensions",
    "plugins",
    VERSIONS,
];

enum Pin<'doc> {
    Exact(&'doc str),
    Missing,
    Shared(&'doc str),
}

#[inline]
#[must_use]
pub fn catalog_words(text: &str) -> String {
    text.to_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

#[inline]
#[must_use]
pub fn is_catalog_alias(alias: &str) -> bool {
    alias.len() > 1
        && alias.starts_with(|character: char| character.is_ascii_lowercase())
        && alias
            .split('-')
            .next()
            .is_some_and(|first| !RESERVED.contains(&first))
}

#[inline]
#[must_use]
pub fn long_catalog_alias(group: &str, short: &str) -> String {
    let long = catalog_words(&format!("{group}-{short}"));
    if is_catalog_alias(&long) {
        long
    } else {
        format!("lib-{long}")
    }
}

fn free_alias(libraries: &Table, name: &str) -> Result<String, Error> {
    let (group, artifact) = name
        .split_once(':')
        .ok_or_else(|| Error::new(format!("{name:?} is not group:artifact")))?;
    let taken: BTreeSet<String> = libraries
        .iter()
        .map(|(key, _)| catalog_words(key))
        .collect();
    let short = catalog_words(artifact);
    if is_catalog_alias(&short) && !taken.contains(&short) {
        return Ok(short);
    }
    let long = long_catalog_alias(group, &short);
    if taken.contains(&long) {
        return Err(Error::new(format!(
            "{long:?} already names another library; add {name:?} under another name by hand"
        )));
    }
    Ok(long)
}

#[derive(Debug)]
pub struct CatalogLibrary {
    pub module: String,
    pub fields: Vec<(&'static str, String)>,
    pub pinned: bool,
}

#[derive(Debug)]
pub struct CatalogBundle {
    pub name: String,
    pub members: Vec<usize>,
}

const VARIANT: [&str; 2] = ["classifier", "package"];

const BOM: &str = "is_bom";

fn variant<'a>(value: impl Fn(&str) -> Option<&'a str>) -> [Option<&'a str>; 2] {
    VARIANT.map(value)
}

fn unused_alias(libraries: &Table, module: &str) -> String {
    let (group, artifact) = module.split_once(':').unwrap_or(("", module));
    let taken: BTreeSet<String> = libraries
        .iter()
        .map(|(key, _)| catalog_words(key))
        .collect();
    let short = catalog_words(artifact);
    if is_catalog_alias(&short) && !taken.contains(&short) {
        return short;
    }
    let long = long_catalog_alias(group, &short);
    let mut name = long.clone();
    let mut next = 2u32;
    while taken.contains(&name) {
        name = format!("{long}-{next}");
        next = next.saturating_add(1);
    }
    name
}

fn with_field(item: &mut Item, key: &str, value: &str) -> bool {
    let coordinates = item
        .as_str()
        .and_then(|text| text.rsplit_once(':'))
        .map(|(module, version)| (module.to_owned(), version.to_owned()));
    if let Some((module, version)) = coordinates {
        let mut library = InlineTable::new();
        let _module = library.insert("module", module.into());
        let _version = library.insert(VERSION, version.into());
        *item = toml_edit::value(library);
    }
    if let Some(table) = item.as_inline_table_mut() {
        if table.contains_key(key) {
            return false;
        }
        if let Some((_, last)) = table.iter_mut().last() {
            last.decor_mut().set_suffix("");
        }
        let _added = table.insert(key, value.into());
        if let Some(mark) = table.get_mut(key) {
            mark.decor_mut().set_suffix(" ");
        }
        return true;
    }
    let Some(table) = item.as_table_like_mut() else {
        return false;
    };
    if table.contains_key(key) {
        return false;
    }
    drop(table.insert(key, toml_edit::value(value)));
    true
}

#[inline]
pub fn amend_catalog(
    text: &str,
    wanted: &[CatalogLibrary],
    bundles: &[CatalogBundle],
    excluded: &[String],
) -> Result<String, Error> {
    let mut doc = editable(text)?;
    let table = doc
        .entry(LIBRARIES)
        .or_insert_with(toml_edit::table)
        .as_table_mut()
        .ok_or_else(|| Error::new("[libraries] is not a table"))?;
    let is_sorted = table.iter().map(|(key, _)| key).is_sorted();
    let mut changed = false;
    let mut aliases = Vec::with_capacity(wanted.len());
    for library in wanted {
        let wanted_variant = variant(|name| {
            library
                .fields
                .iter()
                .find(|field| field.0 == name)
                .map(|field| field.1.as_str())
        });
        let found = table.iter().find_map(|(alias, item)| {
            let (module, pin) = module_and_pin(item)?;
            let fields = item.as_table_like();
            let same = module == library.module
                && variant(|name| fields?.get(name)?.as_str()) == wanted_variant;
            same.then(|| (alias.to_owned(), matches!(pin, Pin::Missing)))
        });
        if let Some((alias, is_bare)) = found {
            for (name, value) in &library.fields {
                if *name == BOM || (*name == VERSION && library.pinned && is_bare) {
                    changed |= table
                        .get_mut(&alias)
                        .is_some_and(|item| with_field(item, name, value));
                }
            }
            aliases.push(alias);
            continue;
        }
        let mut entry = InlineTable::new();
        let _module = entry.insert("module", library.module.as_str().into());
        for (name, value) in &library.fields {
            let _field = entry.insert(*name, value.as_str().into());
        }
        let alias = unused_alias(table, &library.module);
        drop(table.insert(&alias, toml_edit::value(entry)));
        aliases.push(alias);
        changed = true;
    }
    if is_sorted && changed {
        table.sort_values();
    }
    changed |= add_bundles(&mut doc, &aliases, bundles)?;
    changed |= add_excluded(&mut doc, excluded)?;
    if !changed {
        return Ok(text.to_owned());
    }
    Ok(like_original(text, &doc.to_string()))
}

fn add_excluded(doc: &mut DocumentMut, excluded: &[String]) -> Result<bool, Error> {
    if excluded.is_empty() {
        return Ok(false);
    }
    let listed = doc
        .entry(EXCLUDED)
        .or_insert_with(|| toml_edit::value(Array::new()))
        .as_array_mut()
        .ok_or_else(|| Error::new("excluded_artifacts is not a list"))?;
    let mut changed = false;
    for module in excluded {
        if !listed.iter().any(|item| item.as_str() == Some(module)) {
            listed.push(module.as_str());
            changed = true;
        }
    }
    Ok(changed)
}

fn add_bundles(
    doc: &mut DocumentMut,
    aliases: &[String],
    bundles: &[CatalogBundle],
) -> Result<bool, Error> {
    if bundles.is_empty() {
        return Ok(false);
    }
    let table = doc
        .entry(BUNDLES)
        .or_insert_with(toml_edit::table)
        .as_table_mut()
        .ok_or_else(|| Error::new("[bundles] is not a table"))?;
    let mut changed = false;
    for bundle in bundles {
        if table.contains_key(&bundle.name) {
            continue;
        }
        let mut members: Vec<&str> = bundle
            .members
            .iter()
            .filter_map(|&member| aliases.get(member))
            .map(String::as_str)
            .collect();
        members.sort_unstable();
        let listed: Array = members.into_iter().collect();
        drop(table.insert(&bundle.name, toml_edit::value(listed)));
        changed = true;
    }
    Ok(changed)
}

fn module_and_pin(item: &Item) -> Option<(String, Pin<'_>)> {
    if let Some(coordinates) = item.as_str() {
        let (module, version) = coordinates.rsplit_once(':')?;
        return Some((module.to_owned(), Pin::Exact(version)));
    }
    let table = item.as_table_like()?;
    let text = |key: &str| table.get(key).and_then(Item::as_str);
    let module = match text("module") {
        Some(module) => module.to_owned(),
        None => format!("{}:{}", text("group")?, text("name")?),
    };
    Some((module, pin(table)))
}

fn pin(table: &dyn TableLike) -> Pin<'_> {
    let Some(version) = table.get(VERSION) else {
        return Pin::Missing;
    };
    if let Some(exact) = version.as_str() {
        return Pin::Exact(exact);
    }
    version
        .as_table_like()
        .and_then(|fields| fields.get("ref"))
        .and_then(Item::as_str)
        .map_or(Pin::Missing, Pin::Shared)
}

fn table_of<'doc>(root: &'doc Table, name: &str) -> Option<&'doc dyn TableLike> {
    root.get(name)?.as_table_like()
}

fn entries<'doc>(root: &'doc Table, name: &str) -> impl Iterator<Item = (&'doc str, &'doc Item)> {
    table_of(root, name).into_iter().flat_map(TableLike::iter)
}

fn libraries_of<'doc>(root: &'doc Table, module: &str) -> Vec<(&'doc str, Pin<'doc>)> {
    entries(root, LIBRARIES)
        .filter_map(|(alias, item)| {
            let (found, pinned) = module_and_pin(item)?;
            (found == module).then_some((alias, pinned))
        })
        .collect()
}

fn shared_versions(root: &Table) -> BTreeSet<&str> {
    entries(root, LIBRARIES)
        .chain(entries(root, "plugins"))
        .filter_map(|(_, item)| match pin(item.as_table_like()?) {
            Pin::Shared(name) => Some(name),
            Pin::Exact(_) | Pin::Missing => None,
        })
        .collect()
}

fn set_text(item: Option<&mut Item>, text: &str) -> bool {
    let Some(value) = item
        .filter(|found| found.is_str())
        .and_then(Item::as_value_mut)
    else {
        return false;
    };
    let decor = value.decor().clone();
    *value = Value::from(text);
    *value.decor_mut() = decor;
    true
}

fn field<'doc>(doc: &'doc mut DocumentMut, table: &str, key: &str) -> Option<&'doc mut Item> {
    doc.get_mut(table)?.as_table_like_mut()?.get_mut(key)
}

fn without_entries(text: &str, table: &str, names: &BTreeSet<String>) -> Result<String, Error> {
    let doc = parsed(text)?;
    let mut found = Vec::new();
    if let Some(items) = table_of(&doc, table) {
        for name in names {
            if let (Some(key), Some(item)) = (items.key(name), items.get(name)) {
                spans(key, item, &mut found);
            }
        }
    }
    found.sort_by_key(|span| core::cmp::Reverse(span.start));
    let mut out = text.to_owned();
    for span in found {
        let start = line_start(&out, span.start)?;
        let end = line_end(&out, span.end)?;
        out = replace(&out, start..end, "")?;
    }
    Ok(out)
}

fn bundled(text: &str, names: &BTreeSet<String>) -> Result<Option<[Range<usize>; 2]>, Error> {
    let doc = parsed(text)?;
    Ok(entries(&doc, "bundles")
        .filter_map(|(_, item)| item.as_array())
        .find_map(|list: &Array| {
            let member = list
                .iter()
                .find(|value| value.as_str().is_some_and(|name| names.contains(name)))?;
            Some([list.span()?, member.span()?])
        }))
}

impl Format for VersionCatalog {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        if new.group != NORMAL {
            return Err(Error::new(
                "a version catalog has no dependency groups; add the package without one",
            ));
        }
        if self.declares(text, new.name)? {
            return self.set_requirement(text, new.name, new.requirement);
        }
        let mut doc = editable(text)?;
        let table = doc
            .entry(LIBRARIES)
            .or_insert_with(toml_edit::table)
            .as_table_mut()
            .ok_or_else(|| Error::new("[libraries] is not a table"))?;
        let alias = free_alias(table, new.name)?;
        let is_sorted = table.iter().map(|(key, _)| key).is_sorted();
        let mut library = InlineTable::new();
        let _module = library.insert("module", new.name.into());
        let _version = library.insert(VERSION, new.requirement.into());
        drop(table.insert(&alias, toml_edit::value(library)));
        if is_sorted {
            table.sort_values();
        }
        Ok(like_original(text, &doc.to_string()))
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        let is_range = requirement.starts_with(['[', ']', '('])
            || requirement.ends_with('+')
            || requirement.starts_with("latest.");
        (!is_range).then(|| version.to_owned())
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let doc = parsed(text)?;
        let versions = table_of(&doc, VERSIONS);
        let mut dependencies = Vec::new();
        for (alias, item) in entries(&doc, LIBRARIES) {
            let line = table_of(&doc, LIBRARIES)
                .and_then(|table| table.key(alias))
                .and_then(Key::span)
                .map_or(1, |span| line_of(text, span.start));
            let Some((name, pinned)) = module_and_pin(item) else {
                return Err(Error::at(
                    line,
                    format!("library {alias:?} names no module"),
                ));
            };
            let requirement = match pinned {
                Pin::Exact(version) => version,
                Pin::Missing => "",
                Pin::Shared(reference) => versions
                    .and_then(|table| table.get(reference))
                    .and_then(Item::as_str)
                    .unwrap_or_default(),
            };
            let options = item
                .as_table_like()
                .into_iter()
                .flat_map(TableLike::iter)
                .filter(|(key, _)| !IDENTITY.contains(key))
                .map(|(key, value)| format!("{key} = {}", value.to_string().trim()))
                .collect();
            dependencies.push(Dependency {
                group: NORMAL.to_owned(),
                line,
                name,
                options,
                requirement: requirement.to_owned(),
            });
        }
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let doc = parsed(text)?;
        let found = libraries_of(&doc, name);
        if found.is_empty() {
            return Err(Error::absent(name));
        }
        let aliases = found.iter().map(|(alias, _)| (*alias).to_owned()).collect();
        let mut out = without_entries(text, LIBRARIES, &aliases)?;
        while let Some([list, member]) = bundled(&out, &aliases)? {
            out = cut(&out, &list, &member)?;
        }
        let left = parsed(&out)?;
        let kept = shared_versions(&left);
        let versions = found
            .iter()
            .filter_map(|(_, pinned)| match *pinned {
                Pin::Shared(reference) if !kept.contains(reference) => Some(reference.to_owned()),
                Pin::Exact(_) | Pin::Missing | Pin::Shared(_) => None,
            })
            .collect();
        without_entries(&out, VERSIONS, &versions)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let doc = parsed(text)?;
        let found = libraries_of(&doc, name);
        if found.is_empty() {
            return Err(Error::absent(name));
        }
        let mut edited = editable(text)?;
        for (alias, pinned) in found {
            let done = match pinned {
                Pin::Exact(_) => {
                    let library = field(&mut edited, LIBRARIES, alias);
                    if library.as_ref().is_some_and(|item| item.is_str()) {
                        set_text(library, &format!("{name}:{requirement}"))
                    } else {
                        let version = library
                            .and_then(Item::as_table_like_mut)
                            .and_then(|table| table.get_mut(VERSION));
                        set_text(version, requirement)
                    }
                }
                Pin::Missing => false,
                Pin::Shared(reference) => {
                    set_text(field(&mut edited, VERSIONS, reference), requirement)
                }
            };
            if !done {
                return Err(Error::new(format!(
                    "{name:?} has no single version to change"
                )));
            }
        }
        Ok(like_original(text, &edited.to_string()))
    }
}
