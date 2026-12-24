use alloc::collections::BTreeMap;

use dx_error::{DxError, Location};
use dx_module_bazel::{Call, MODULE_BAZEL, ModuleFile, Value, label_path, rules_dx_labels};

use crate::choices;
use crate::settings_table_gen::{DEFAULT, TAGS};
use crate::table::{AttrSpec, Kind, TagSpec};

const EXTENSION_FILE: &str = "//core:extensions.bzl";

const EXTENSION: &str = "dx";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Attr {
    Flag(bool),
    List(Vec<String>),
    Number(i32),
    Text(String),
}

pub(crate) fn failure(place: &Location, message: &str) -> DxError {
    let at = place
        .line()
        .map(|line| format!(":{line}"))
        .unwrap_or_default();
    DxError::failure(format!("{}{at}: {message}", place.file())).with_location(Some(place.clone()))
}

#[derive(Clone, Debug)]
pub(crate) struct Tag {
    pub(crate) attrs: BTreeMap<&'static str, Attr>,
    pub(crate) name: &'static str,
    pub(crate) place: Location,
}

impl Tag {
    pub(crate) fn flag(&self, key: &str) -> bool {
        matches!(self.attrs.get(key), Some(&Attr::Flag(true)))
    }

    pub(crate) fn list(&self, key: &str) -> Option<&[String]> {
        match self.attrs.get(key) {
            Some(Attr::List(items)) if *items != DEFAULT => Some(items),
            _ => None,
        }
    }

    pub(crate) fn items(&self, key: &str) -> Vec<String> {
        match self.attrs.get(key) {
            Some(Attr::List(items)) => items.clone(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn percent(&self, key: &str) -> Option<u32> {
        match self.attrs.get(key) {
            Some(&Attr::Number(number)) => {
                u32::try_from(number).ok().filter(|percent| *percent > 0)
            }
            _ => None,
        }
    }

    pub(crate) fn text(&self, key: &str) -> &str {
        match self.attrs.get(key) {
            Some(Attr::Text(text)) => text,
            _ => "",
        }
    }
}

fn read_attr(kind: Kind, value: &Value) -> Option<Attr> {
    match kind {
        Kind::Flag => match value.as_ident() {
            Some("True") => Some(Attr::Flag(true)),
            Some("False") => Some(Attr::Flag(false)),
            _ => None,
        },
        Kind::Percent => value.as_int().map(Attr::Number),
        Kind::List | Kind::Paths | Kind::Targets => value
            .as_list()
            .and_then(|items| {
                items
                    .iter()
                    .map(|item| Some(item.as_str_literal()?.value.clone()))
                    .collect::<Option<Vec<_>>>()
            })
            .map(Attr::List),
        Kind::Choice(_) | Kind::Header | Kind::Text => value
            .as_str_literal()
            .map(|literal| Attr::Text(literal.value.clone())),
    }
}

fn read_tag(spec: &TagSpec, call: &Call) -> Result<BTreeMap<&'static str, Attr>, String> {
    let tag = format!("`{EXTENSION}.{}`", spec.name);
    if call.unpacked || !call.positional.is_empty() {
        return Err(format!(
            "{tag} takes only `name = value` arguments; {}",
            choices(spec.attrs.iter().map(|attr| attr.name))
        ));
    }
    let mut attrs = BTreeMap::new();
    for entry in &call.named {
        let (key, value) = (&entry.0, &entry.1);
        let Some(attr) = spec.attrs.iter().find(|attr| attr.name == key) else {
            return Err(format!(
                "{tag} has no attribute `{key}`; {}",
                choices(spec.attrs.iter().map(|attr| attr.name))
            ));
        };
        let read = read_attr(attr.kind, value)
            .ok_or_else(|| format!("`{key}` of {tag} must be {}, written out", attr.wanted))?;
        let _unique = attrs.insert(attr.name, read);
    }
    let missing = |attr: &&AttrSpec| attr.required && !attrs.contains_key(attr.name);
    match spec.attrs.iter().find(missing) {
        Some(attr) => Err(format!("{tag} needs `{}`", attr.name)),
        None => Ok(attrs),
    }
}

pub(crate) fn read(files: &[(Option<String>, ModuleFile)]) -> Result<Vec<Tag>, DxError> {
    let labels = rules_dx_labels(files, EXTENSION_FILE);
    let mut tags = Vec::new();
    for entry in files {
        let (label, file) = (&entry.0, &entry.1);
        let place = Location::new(match *label {
            Some(ref included) => label_path(included).unwrap_or_else(|_| included.clone()),
            None => MODULE_BAZEL.to_owned(),
        });
        let at = |line: usize| place.clone().with_line(Some(line));
        let unread = file
            .unread_extension_use(&labels, EXTENSION)
            .map_err(|error| failure(&place.clone().with_line(error.line()), &error.to_string()))?;
        if let Some(line) = unread {
            return Err(failure(
                &at(line),
                &format!(
                    "dx cannot read this use of the `{EXTENSION}` extension; write `name = use_extension(...)` and one plain `name.tag(...)` call per tag"
                ),
            ));
        }
        let bindings: Vec<&str> = labels
            .iter()
            .flat_map(|name| file.extension_bindings(name, EXTENSION))
            .map(|(binding, _)| binding)
            .collect();
        for call in file.calls() {
            let Some((_, name)) = call
                .name
                .split_once('.')
                .filter(|(proxy, _)| bindings.contains(proxy))
            else {
                continue;
            };
            let spec = TAGS.iter().find(|spec| spec.name == name).ok_or_else(|| {
                let known = choices(TAGS.iter().map(|spec| spec.name));
                failure(
                    &at(call.line),
                    &format!("`{EXTENSION}` has no tag `{name}`; {known}"),
                )
            })?;
            tags.push(Tag {
                attrs: read_tag(spec, call).map_err(|error| failure(&at(call.line), &error))?,
                name: spec.name,
                place: at(call.line),
            });
        }
    }
    Ok(tags)
}
