use crate::cargo::{editable, parsed, spans};
use crate::list::like_original;
use crate::list::{line_end, line_of, line_start, replace};
use crate::{Dependency, Error, Format, Manifest, NORMAL, New};
use core::cmp::Reverse;
use toml_edit::{Item, Key, Table, TableLike, Value};

#[derive(Clone, Copy, Debug)]
pub struct JuliaProject;

const COMPAT: &str = "compat";
const DEPS: &str = "deps";

impl Format for JuliaProject {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        if new.group != NORMAL {
            return Err(Error::new("Project.toml has no dependency groups"));
        }
        if self.declares(text, new.name)? {
            return self.set_requirement(text, new.name, new.requirement);
        }
        if new.id.is_empty() {
            return Err(Error::new(format!(
                "Project.toml needs the UUID of {:?}",
                new.name
            )));
        }
        let text = put(text, DEPS, new.name, new.id)?;
        put(&text, COMPAT, new.name, new.requirement)
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        if requirement.contains(',') {
            return None;
        }
        match requirement.chars().next() {
            Some(operator @ ('=' | '~')) => Some(format!("{operator}{version}")),
            Some('^' | '0'..='9') | None => Some(version.to_owned()),
            Some(_) => None,
        }
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let doc = parsed(text)?;
        let compat = doc.get(COMPAT).and_then(Item::as_table_like);
        let dependencies = doc
            .get(DEPS)
            .and_then(Item::as_table_like)
            .into_iter()
            .flat_map(|deps| deps.iter().map(move |(name, id)| (deps, name, id)))
            .map(|(deps, name, id)| Dependency {
                group: NORMAL.to_owned(),
                line: deps
                    .key(name)
                    .and_then(Key::span)
                    .map_or(1, |span| line_of(text, span.start)),
                name: name.to_owned(),
                options: id.as_str().map(str::to_owned).into_iter().collect(),
                requirement: compat
                    .and_then(|table| table.get(name)?.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
            })
            .collect();
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        if !self.declares(text, name)? {
            return Err(Error::absent(name));
        }
        let doc = parsed(text)?;
        let mut found = Vec::new();
        for section in [DEPS, COMPAT, "sources"] {
            let table = doc.get(section).and_then(Item::as_table);
            if let Some((key, item)) =
                table.and_then(|table| Some((table.key(name)?, table.get(name)?)))
            {
                spans(key, item, &mut found);
            }
        }
        found.sort_by_key(|span| Reverse(span.start));
        let mut out = text.to_owned();
        for span in found {
            let lines = line_start(&out, span.start)?..line_end(&out, span.end)?;
            out = replace(&out, lines, "")?;
        }
        if self.declares(&out, name)? {
            return Err(Error::new(format!("cannot remove {name:?} from its table")));
        }
        Ok(out)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        if !self.declares(text, name)? {
            return Err(Error::absent(name));
        }
        put(text, COMPAT, name, requirement)
    }
}

fn put(text: &str, section: &str, name: &str, value: &str) -> Result<String, Error> {
    let mut doc = editable(text)?;
    let table = doc
        .entry(section)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or_else(|| Error::new(format!("{section} is not a table")))?;
    if let Some(old) = table.get_mut(name).and_then(Item::as_value_mut) {
        let decor = old.decor().clone();
        *old = Value::from(value);
        *old.decor_mut() = decor;
    } else {
        let is_sorted = table.iter().is_sorted_by_key(|(key, _)| key.to_owned());
        let is_empty = TableLike::is_empty(table);
        drop(table.insert(name, toml_edit::value(value)));
        if is_sorted && !is_empty {
            table.sort_values();
        }
    }
    Ok(like_original(text, &doc.to_string()))
}
