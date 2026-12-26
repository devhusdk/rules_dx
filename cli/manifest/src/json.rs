use crate::list::{append, cut, eol, indent, line_of, part, replace};
use crate::{Dependency, Error, Manifest, New};
use core::ops::Range;
use serde_json::{Map, Value};

#[derive(Debug)]
pub struct JsonScan<'a> {
    pub at: usize,
    pub text: &'a str,
}

impl JsonScan<'_> {
    fn bad(&self) -> Error {
        Error::at(line_of(self.text, self.at), "manifest is not valid JSON")
    }

    #[inline]
    pub fn members(&mut self) -> Result<Vec<(String, usize)>, Error> {
        self.skip_ws();
        if !self.rest()?.starts_with('{') {
            return Err(self.bad());
        }
        self.at = self.at.saturating_add(1);
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.rest()?.starts_with('}') {
                return Ok(out);
            }
            if self.rest()?.starts_with(',') {
                self.at = self.at.saturating_add(1);
                continue;
            }
            let start = self.at;
            let end = self.string_end()?;
            let key: String =
                serde_json::from_str(self.text.get(start..end).ok_or_else(|| self.bad())?)
                    .ok()
                    .ok_or_else(|| self.bad())?;
            self.skip_ws();
            if !self.rest()?.starts_with(':') {
                return Err(self.bad());
            }
            self.at = self.at.saturating_add(1);
            self.skip_ws();
            let value_at = self.at;
            self.skip_value()?;
            out.push((key, value_at));
        }
    }

    pub(crate) fn rest(&self) -> Result<&str, Error> {
        self.text.get(self.at..).ok_or_else(|| self.bad())
    }

    #[inline]
    pub fn skip_value(&mut self) -> Result<(), Error> {
        self.skip_ws();
        match self.rest()?.chars().next() {
            Some('"') => self.string_end().map(|_| ()),
            Some(open @ ('{' | '[')) => {
                let close = if open == '{' { '}' } else { ']' };
                self.at = self.at.saturating_add(1);
                loop {
                    self.skip_ws();
                    if self.rest()?.starts_with(close) {
                        self.at = self.at.saturating_add(1);
                        return Ok(());
                    }
                    if self.rest()?.starts_with(',') {
                        self.at = self.at.saturating_add(1);
                        continue;
                    }
                    if open == '{' {
                        self.skip_value()?;
                        self.skip_ws();
                        if !self.rest()?.starts_with(':') {
                            return Err(self.bad());
                        }
                        self.at = self.at.saturating_add(1);
                    }
                    self.skip_value()?;
                }
            }
            Some(_) => {
                let rest = self.rest()?;
                let len = rest
                    .find([',', '}', ']', ' ', '\t', '\n', '\r'])
                    .unwrap_or(rest.len());
                if len == 0 {
                    return Err(self.bad());
                }
                self.at = self.at.saturating_add(len);
                Ok(())
            }
            None => Err(self.bad()),
        }
    }

    #[inline]
    pub fn skip_ws(&mut self) {
        while self
            .text
            .get(self.at..)
            .is_some_and(|rest| rest.starts_with([' ', '\t', '\n', '\r']))
        {
            self.at = self.at.saturating_add(1);
        }
    }

    #[inline]
    pub(crate) fn string_end(&mut self) -> Result<usize, Error> {
        let bytes = self.text.as_bytes();
        let mut index = self.at.saturating_add(1);
        while index < bytes.len() {
            match bytes.get(index) {
                Some(&b'\\') => index += 2,
                Some(&b'"') => {
                    self.at = index.saturating_add(1);
                    return Ok(self.at);
                }
                _ => index += 1,
            }
        }
        Err(self.bad())
    }
}

pub(crate) struct Sections {
    pub(crate) file: &'static str,
    pub(crate) keys: &'static [(&'static str, &'static str)],
}

struct Entry {
    group: &'static str,
    key: Range<usize>,
    list: Range<usize>,
    name: String,
    value: Range<usize>,
}

impl Sections {
    pub(crate) fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        let key = self.key(new.group)?;
        let entries = self.entries(text)?;
        if let Some(entry) = entries
            .iter()
            .find(|entry| entry.group == new.group && entry.name == new.name)
        {
            return replace_requirement(text, entry, new.requirement);
        }
        let mut expected = root(text)?;
        let section = expected
            .entry(key)
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(section) = section.as_object_mut() {
            drop(section.insert(new.name.to_owned(), Value::from(new.requirement)));
        }
        let line = format!(
            "{}: {}",
            Value::from(new.name),
            Value::from(new.requirement)
        );
        let last = entries.iter().rfind(|entry| entry.group == new.group);
        let out = self.insert(text, key, &line, last)?;
        if root(&out)? == expected {
            Ok(out)
        } else {
            Err(Error::new("edit did not round-trip"))
        }
    }

    fn entries(&self, text: &str) -> Result<Vec<Entry>, Error> {
        drop(root(text)?);
        let mut scan = JsonScan { at: 0, text };
        let mut found = Vec::new();
        let mut seen = Vec::new();
        for (section, at) in scan.members()? {
            let Some((group, key)) = self.keys.iter().find(|(_, key)| *key == section) else {
                continue;
            };
            let line = line_of(text, at);
            if seen.contains(key) {
                return Err(Error::at(line, format!("duplicate {key:?} section")));
            }
            seen.push(key);
            scan.at = at;
            if !scan.rest()?.starts_with('{') {
                return Err(Error::at(line, format!("{key:?} is not an object")));
            }
            let members = scan.members()?;
            let list = at..scan.at.saturating_add(1);
            for (name, value) in members {
                scan.at = value;
                scan.skip_value()?;
                let quoted = Value::from(name.as_str()).to_string();
                let key_start = part(text, ..value)?
                    .rfind(&quoted)
                    .ok_or_else(|| Error::at(line_of(text, value), "escaped package name"))?;
                found.push(Entry {
                    group,
                    key: key_start..key_start.saturating_add(quoted.len()),
                    list: list.clone(),
                    name,
                    value: value..scan.at,
                });
            }
        }
        Ok(found)
    }

    fn insert(
        &self,
        text: &str,
        key: &str,
        line: &str,
        last: Option<&Entry>,
    ) -> Result<String, Error> {
        let mut scan = JsonScan { at: 0, text };
        let members = scan.members()?;
        let close = scan.at;
        let Some(&(_, last_value)) = members.last() else {
            return Err(Error::new("manifest root has no members"));
        };
        let unit = indent(text, last_value)?;
        let is_multiline = part(text, ..close)?.trim_start().contains('\n');
        let eol = eol(text);
        let body = if is_multiline {
            format!("{{{eol}{unit}{unit}{line}{eol}{unit}}}")
        } else {
            format!("{{ {line} }}")
        };
        if let Some(&(_, at)) = members.iter().find(|(name, _)| name == key) {
            scan.at = at;
            drop(scan.members()?);
            let end = scan.at;
            return match last {
                Some(entry) => append(text, end, &(entry.key.start..entry.value.end), line),
                None => replace(text, at..end.saturating_add(1), &body),
            };
        }
        let rank = |name: &str| self.keys.iter().position(|&(_, known)| known == name);
        let own = rank(key);
        let earlier = members
            .iter()
            .rfind(|(name, _)| rank(name).is_some_and(|other| Some(other) < own));
        let later = members
            .iter()
            .position(|(name, _)| rank(name) > own)
            .and_then(|index| members.get(index.checked_sub(1)?));
        scan.at = earlier.or(later).map_or(last_value, |member| member.1);
        scan.skip_value()?;
        let at = scan.at;
        let lead = if is_multiline {
            format!(",{eol}{unit}")
        } else {
            ", ".to_owned()
        };
        replace(text, at..at, &format!("{lead}\"{key}\": {body}"))
    }

    fn key(&self, group: &str) -> Result<&'static str, Error> {
        if let Some((_, key)) = self.keys.iter().find(|(name, _)| *name == group) {
            return Ok(key);
        }
        let known: Vec<&str> = self
            .keys
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| !name.is_empty())
            .collect();
        Err(Error::new(format!(
            "{} has no group {group:?}; use one of: {}",
            self.file,
            known.join(", ")
        )))
    }

    pub(crate) fn read(&self, text: &str) -> Result<Manifest, Error> {
        let dependencies = self
            .entries(text)?
            .into_iter()
            .map(|entry| {
                let value = part(text, entry.value.clone())?;
                Ok(Dependency {
                    group: entry.group.to_owned(),
                    line: line_of(text, entry.key.start),
                    name: entry.name,
                    options: Vec::new(),
                    requirement: serde_json::from_str(value).unwrap_or_else(|_| value.to_owned()),
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Manifest { dependencies })
    }

    pub(crate) fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let mut out = None;
        for entry in self.entries(text)?.iter().rev() {
            if entry.name == name {
                let current = out.as_deref().unwrap_or(text);
                out = Some(cut(
                    current,
                    &entry.list,
                    &(entry.key.start..entry.value.end),
                )?);
            }
        }
        let out = out.ok_or_else(|| Error::absent(name))?;
        drop(root(&out)?);
        Ok(out)
    }

    pub(crate) fn set_requirement(
        &self,
        text: &str,
        name: &str,
        requirement: &str,
    ) -> Result<String, Error> {
        let mut out = None;
        for entry in self.entries(text)?.iter().rev() {
            if entry.name == name {
                let current = out.as_deref().unwrap_or(text);
                out = Some(replace_requirement(current, entry, requirement)?);
            }
        }
        out.ok_or_else(|| Error::absent(name))
    }
}

fn replace_requirement(text: &str, entry: &Entry, requirement: &str) -> Result<String, Error> {
    if !part(text, entry.value.clone())?.starts_with('"') {
        return Err(Error::at(
            line_of(text, entry.value.start),
            format!("{:?} requirement is not a string", entry.name),
        ));
    }
    replace(
        text,
        entry.value.clone(),
        &Value::from(requirement).to_string(),
    )
}

fn root(text: &str) -> Result<Map<String, Value>, Error> {
    match serde_json::from_str(text) {
        Ok(Value::Object(root)) => Ok(root),
        Ok(_) => Err(Error::new("manifest root is not an object")),
        Err(error) => Err(Error::new(format!("manifest is not valid JSON: {error}"))),
    }
}
