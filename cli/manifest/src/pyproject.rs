use crate::cargo::invalid;
use crate::list::like_original;
use crate::list::{append, cut, eol, line_of, part, replace};
use crate::{DEV, Dependency, Error, Format, Manifest, NORMAL, New, keep_one_of};
use core::ops::Range;
use dx_ecosystems::pep503_name;
use toml_edit::{Array, Document, DocumentMut, Item, Value};

#[derive(Clone, Copy, Debug)]
pub struct Pyproject;

const EXTRA: &str = "extra:";

struct Entry {
    group: String,
    list: Range<usize>,
    requirement: Requirement,
    span: Range<usize>,
}

struct Requirement {
    extras: String,
    marker: String,
    name: String,
    specifier: String,
}

impl Requirement {
    fn parse(text: &str) -> Result<Self, String> {
        let trimmed = text.trim();
        let name_end = trimmed
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')))
            .unwrap_or(trimmed.len());
        let (name, rest) = trimmed.split_at(name_end);
        let rest = rest.trim_start();
        let (extras, rest) = if rest.starts_with('[') {
            let close = rest
                .find(']')
                .ok_or_else(|| format!("unterminated extras in {text:?}"))?;
            rest.split_at_checked(close.saturating_add(1))
                .ok_or_else(|| format!("unterminated extras in {text:?}"))?
        } else {
            ("", rest)
        };
        let marks = if rest.trim_start().starts_with('@') {
            " ;"
        } else {
            ";"
        };
        let (specifier, marker) = rest.find(marks).map_or((rest, ""), |at| rest.split_at(at));
        Ok(Self {
            extras: extras.to_owned(),
            marker: marker.trim().to_owned(),
            name: name.to_owned(),
            specifier: specifier.trim().to_owned(),
        })
    }

    fn with(&self, specifier: &str) -> Result<String, String> {
        if self.specifier.starts_with(['@', '(']) {
            return Err(format!(
                "{:?} is a direct reference or parenthesized, so it has no version to change",
                self.name
            ));
        }
        let space = if self.marker.is_empty() { "" } else { " " };
        Ok(format!(
            "{}{}{specifier}{space}{}",
            self.name, self.extras, self.marker
        ))
    }
}

impl Format for Pyproject {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        if let Some(entry) = entries(text)?.iter().find(|entry| {
            entry.group == new.group && self.same_name(&entry.requirement.name, new.name)
        }) {
            return change(text, entry, new.requirement);
        }
        let path = path_of(new.group);
        let line = Value::from(format!("{}{}", new.name, new.requirement)).to_string();
        let doc = parsed(text)?;
        let section = path
            .iter()
            .try_fold(doc.as_item(), |item, key| item.get(key));
        let out = match section {
            Some(item) => {
                let array = item
                    .as_array()
                    .ok_or_else(|| Error::new(format!("{} is not an array", path.join("."))))?;
                push(text, array, &line)?
            }
            None => create(text, &path, &line)?,
        };
        let kept = self.read(&out)?.dependencies.iter().any(|dependency| {
            dependency.group == new.group
                && dependency.name == new.name
                && dependency.requirement == new.requirement
        });
        if kept {
            Ok(out)
        } else {
            Err(Error::new("edit did not round-trip"))
        }
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        if requirement.is_empty() {
            return Some(self.requirement(version));
        }
        keep_one_of(&["==", "===", "~=", ">="], requirement, version)
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        Ok(Manifest {
            dependencies: entries(text)?
                .into_iter()
                .map(|entry| Dependency {
                    group: entry.group,
                    line: line_of(text, entry.span.start),
                    name: entry.requirement.name,
                    options: [entry.requirement.extras, entry.requirement.marker]
                        .into_iter()
                        .filter(|option| !option.is_empty())
                        .collect(),
                    requirement: entry.requirement.specifier,
                })
                .collect(),
        })
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let mut out = text.to_owned();
        let mut found = matching(text, name)?;
        while let Some(entry) = found.first() {
            out = cut(&out, &entry.list, &entry.span)?;
            found = entries(&out)?;
            found.retain(|other| self.same_name(&other.requirement.name, name));
        }
        Ok(out)
    }

    #[inline]
    fn requirement(&self, version: &str) -> String {
        format!(">={version}")
    }

    #[inline]
    fn same_name(&self, left: &str, right: &str) -> bool {
        pep503_name(left) == pep503_name(right)
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let mut found = matching(text, name)?;
        found.sort_by_key(|entry| core::cmp::Reverse(entry.span.start));
        let mut out = text.to_owned();
        for entry in found {
            out = change(&out, &entry, requirement)?;
        }
        Ok(out)
    }
}

fn change(text: &str, entry: &Entry, requirement: &str) -> Result<String, Error> {
    let new = entry
        .requirement
        .with(requirement)
        .map_err(|message| Error::at(line_of(text, entry.span.start), message))?;
    replace(text, entry.span.clone(), &Value::from(new).to_string())
}

fn create(text: &str, path: &[String], line: &str) -> Result<String, Error> {
    let mut doc: DocumentMut = text.parse().map_err(|error| invalid(text, &error))?;
    let [parents @ .., leaf] = path else {
        return Err(Error::new("no table to add to"));
    };
    let mut item = doc.as_item_mut();
    for key in parents {
        let parent = item
            .as_table_like_mut()
            .ok_or_else(|| Error::new(format!("{key} is not in a table")))?;
        if key == "project" && !parent.contains_key(key) {
            return Err(Error::new("no [project] table"));
        }
        item = parent.entry(key).or_insert_with(toml_edit::table);
    }
    let array: Array = format!("[{line}]")
        .parse::<Value>()
        .ok()
        .and_then(|value| value.as_array().cloned())
        .ok_or_else(|| Error::new(format!("{line} is not a requirement")))?;
    drop(
        item.as_table_like_mut()
            .ok_or_else(|| Error::new(format!("{} is not a table", parents.join("."))))?
            .insert(leaf, toml_edit::value(array)),
    );
    Ok(like_original(text, &doc.to_string()))
}

fn entries(text: &str) -> Result<Vec<Entry>, Error> {
    let doc = parsed(text)?;
    let mut lists = Vec::new();
    let project = doc.get("project");
    lists.extend(
        project
            .and_then(|table| table.get("dependencies"))
            .map(|item| (NORMAL.to_owned(), item)),
    );
    lists.extend(
        doc.get("tool")
            .and_then(|tool| tool.get("uv")?.get("dev-dependencies"))
            .map(|item| (DEV.to_owned(), item)),
    );
    for (prefix, table) in [
        (
            EXTRA,
            project.and_then(|table| table.get("optional-dependencies")),
        ),
        ("", doc.get("dependency-groups")),
    ] {
        lists.extend(
            table
                .and_then(Item::as_table_like)
                .into_iter()
                .flat_map(toml_edit::TableLike::iter)
                .map(|(key, item)| (format!("{prefix}{key}"), item)),
        );
    }
    let mut found = Vec::new();
    for (group, item) in lists {
        let Some(array) = item.as_array() else {
            continue;
        };
        for value in array {
            if let (Some(raw), Some(span), Some(list)) =
                (value.as_str(), value.span(), array.span())
            {
                found.push(Entry {
                    group: group.clone(),
                    list,
                    requirement: Requirement::parse(raw)
                        .map_err(|message| Error::at(line_of(text, span.start), message))?,
                    span,
                });
            }
        }
    }
    Ok(found)
}

fn matching(text: &str, name: &str) -> Result<Vec<Entry>, Error> {
    let mut found = entries(text)?;
    found.retain(|entry| pep503_name(&entry.requirement.name) == pep503_name(name));
    if found.is_empty() {
        return Err(Error::absent(name));
    }
    Ok(found)
}

fn parsed(text: &str) -> Result<Document<&str>, Error> {
    Document::parse(text).map_err(|error| invalid(text, &error))
}

fn path_of(group: &str) -> Vec<String> {
    let parts = match group.strip_prefix(EXTRA) {
        Some(extra) => vec!["project", "optional-dependencies", extra],
        None if group == NORMAL => vec!["project", "dependencies"],
        None => vec!["dependency-groups", group],
    };
    parts.into_iter().map(str::to_owned).collect()
}

fn push(text: &str, array: &Array, line: &str) -> Result<String, Error> {
    let list = array
        .span()
        .ok_or_else(|| Error::new("cannot locate the dependency list"))?;
    let close = list.end.saturating_sub(1);
    if let Some(last) = array.iter().last().and_then(Value::span) {
        return append(text, close, &last, line);
    }
    let open = list.start.saturating_add(1);
    if part(text, open..close)?.trim().is_empty() {
        return replace(text, open..close, line);
    }
    replace(text, open..open, &format!("{}    {line},", eol(text)))
}
