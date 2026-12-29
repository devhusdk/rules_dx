use crate::list::{BOM, eol, line_end, line_of, line_start, part, replace};
use crate::{DEV, Dependency, Error, Format, Manifest, NORMAL, New};
use core::ops::Range;
use dx_semver::Version;
use saphyr_parser::{Event, Parser, ScalarStyle};

#[derive(Clone, Copy, Debug)]
pub struct Pubspec;

const SECTIONS: [(&str, &str); 2] = [(NORMAL, "dependencies"), (DEV, "dev_dependencies")];

struct Section {
    entries: Vec<Entry>,
    group: &'static str,
    is_flow: bool,
    key: Range<usize>,
}

struct Entry {
    item: Range<usize>,
    name: String,
    options: Vec<String>,
    version: Option<Scalar>,
}

struct Scalar {
    at: Range<usize>,
    text: String,
}

struct Level {
    is_map: bool,
    key: Option<Scalar>,
}

impl Format for Pubspec {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        let (group, key) = SECTIONS
            .iter()
            .find(|(group, _)| *group == new.group)
            .ok_or_else(|| {
                Error::new(format!(
                    "pubspec.yaml has no group {:?}; use one of: dev",
                    new.group
                ))
            })?;
        let line = eol(text);
        let value = quoted(new.requirement);
        let found = sections(text)?;
        let Some(section) = found.iter().find(|section| section.group == *group) else {
            let gap = if text.is_empty() || text.ends_with('\n') {
                ""
            } else {
                line
            };
            return Ok(format!(
                "{text}{gap}{line}{key}:{line}  {}: {value}{line}",
                new.name
            ));
        };
        if let Some(entry) = section.entries.iter().find(|entry| entry.name == new.name) {
            return change(text, entry, new.requirement);
        }
        block(text, section)?;
        let is_sorted = section.entries.is_sorted_by_key(|entry| &entry.name);
        let after = section
            .entries
            .iter()
            .rfind(|entry| !is_sorted || entry.name.as_str() < new.name);
        let indent = match section.entries.first() {
            Some(entry) => part(text, line_start(text, entry.item.start)?..entry.item.start)?,
            None => "  ",
        };
        let at = line_end(text, after.map_or(section.key.end, |entry| entry.item.end))?;
        let entry = format!("{indent}{}: {value}", new.name);
        let entry = if part(text, ..at)?.ends_with('\n') {
            format!("{entry}{line}")
        } else {
            format!("{line}{entry}")
        };
        replace(text, at..at, &entry)
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        if let Some(range) = requirement.strip_prefix(">=") {
            let upper = range.trim_start().split_once(' ').map(|(_, upper)| upper);
            return match upper {
                Some(upper) => Some(format!(">={version} {}", admitting(upper, version)?)),
                None => Some(format!(">={version}")),
            };
        }
        let (operator, number) = match requirement.strip_prefix('^') {
            Some(number) => ("^", number),
            None => ("", requirement),
        };
        let is_single = number.starts_with(|ch: char| ch.is_ascii_digit()) && !number.contains(' ');
        is_single.then(|| format!("{operator}{version}"))
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let dependencies = sections(text)?
            .into_iter()
            .flat_map(|section| {
                section.entries.into_iter().map(move |entry| Dependency {
                    group: section.group.to_owned(),
                    line: line_of(text, entry.item.start),
                    name: entry.name,
                    options: entry.options,
                    requirement: entry
                        .version
                        .map(|version| version.text)
                        .unwrap_or_default(),
                })
            })
            .collect();
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let mut out = text.to_owned();
        let mut is_found = false;
        for section in sections(text)?.iter().rev() {
            for entry in section.entries.iter().filter(|entry| entry.name == name) {
                block(text, section)?;
                let lines = line_start(text, entry.item.start)?..line_end(text, entry.item.end)?;
                out = replace(&out, lines, "")?;
                is_found = true;
            }
        }
        if !is_found {
            return Err(Error::absent(name));
        }
        if let Err(error) = sections(&out) {
            return Err(Error::new(format!(
                "removing {name:?} would leave invalid YAML: {}",
                error.message
            )));
        }
        Ok(out)
    }

    #[inline]
    fn requirement(&self, version: &str) -> String {
        format!("^{version}")
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let mut out = text.to_owned();
        let mut is_found = false;
        for section in sections(text)?.iter().rev() {
            for entry in section.entries.iter().filter(|entry| entry.name == name) {
                out = change(&out, entry, requirement)?;
                is_found = true;
            }
        }
        if is_found {
            Ok(out)
        } else {
            Err(Error::absent(name))
        }
    }
}

fn admitting(upper: &str, version: &str) -> Option<String> {
    let upper = upper.trim();
    let (is_inclusive, bound) = match upper.strip_prefix("<=") {
        Some(bound) => (true, bound),
        None => (false, upper.strip_prefix('<')?),
    };
    let limit = Version::parse(bound).ok()?;
    let new = Version::parse(version).ok()?;
    let is_admitted = if is_inclusive {
        new <= limit
    } else {
        let is_early_release =
            new.is_prerelease() && !limit.is_prerelease() && new.same_prefix(&limit, 3);
        new < limit && !is_early_release
    };
    if is_admitted {
        return Some(upper.to_owned());
    }
    let next = if new.major() == 0 {
        format!("0.{}.0", new.minor().checked_add(1)?)
    } else {
        format!("{}.0.0", new.major().checked_add(1)?)
    };
    Some(format!("<{next}"))
}

fn block(text: &str, section: &Section) -> Result<(), Error> {
    if section.is_flow {
        return Err(Error::at(
            line_of(text, section.key.start),
            "the packages are in braces; write one package on each line",
        ));
    }
    Ok(())
}

fn change(text: &str, entry: &Entry, requirement: &str) -> Result<String, Error> {
    let Some(version) = &entry.version else {
        return Err(Error::at(
            line_of(text, entry.item.start),
            format!("{:?} has no version to change", entry.name),
        ));
    };
    let new = match part(text, version.at.clone())?.chars().next() {
        Some(quote @ ('"' | '\'')) => format!("{quote}{requirement}{quote}"),
        _ => quoted(requirement),
    };
    replace(text, version.at.clone(), &new)
}

fn quoted(requirement: &str) -> String {
    if requirement.starts_with(['>', '<']) {
        format!("'{requirement}'")
    } else {
        requirement.to_owned()
    }
}

fn scalar(text: &str, value: &str, style: ScalarStyle, at: Range<usize>) -> Result<Scalar, Error> {
    let raw = part(text, at.clone())?;
    let length = match style {
        ScalarStyle::DoubleQuoted => raw.rfind('"').map(|end| end.saturating_add(1)),
        ScalarStyle::SingleQuoted => raw.rfind('\'').map(|end| end.saturating_add(1)),
        ScalarStyle::Folded | ScalarStyle::Literal | ScalarStyle::Plain => None,
    };
    let length = length.unwrap_or_else(|| raw.trim_end().len());
    Ok(Scalar {
        at: at.start..at.start.saturating_add(length),
        text: value.to_owned(),
    })
}

fn sections(text: &str) -> Result<Vec<Section>, Error> {
    let body = text.strip_prefix(BOM).unwrap_or(text);
    let skipped = text.len().saturating_sub(body.len());
    let offsets: Vec<usize> = body
        .char_indices()
        .map(|(at, _)| at.saturating_add(skipped))
        .collect();
    let byte = |index: usize| offsets.get(index).copied().unwrap_or(text.len());
    let mut found: Vec<Section> = Vec::new();
    let mut levels: Vec<Level> = Vec::new();
    for event in Parser::new_from_str(body) {
        let (event, span) =
            event.map_err(|error| Error::at(error.marker().line(), error.info().to_owned()))?;
        let at = byte(span.start.index())..byte(span.end.index());
        match event {
            Event::Scalar(value, style, ..) => {
                let value = scalar(text, &value, style, at)?;
                let is_key = levels
                    .last()
                    .is_some_and(|level| level.is_map && level.key.is_none());
                if is_key {
                    open(&mut found, &levels, &value);
                    if let Some(level) = levels.last_mut() {
                        level.key = Some(value);
                    }
                } else {
                    fill(&mut found, &levels, value);
                    close(&mut levels);
                }
            }
            Event::Alias(_) => close(&mut levels),
            Event::MappingStart(..) | Event::SequenceStart(..) => {
                if let (Some(section), [_]) = (section(&mut found, &levels), levels.as_slice()) {
                    section.is_flow = part(text, at.start..)?.starts_with('{');
                }
                levels.push(Level {
                    is_map: matches!(event, Event::MappingStart(..)),
                    key: None,
                });
            }
            Event::MappingEnd | Event::SequenceEnd => {
                drop(levels.pop());
                let is_flow = part(text, at.clone())?.starts_with(['}', ']']);
                if let Some(entry) = entry(&mut found, &levels)
                    && is_flow
                {
                    entry.item.end = at.end;
                }
                close(&mut levels);
            }
            Event::DocumentEnd
            | Event::DocumentStart(_)
            | Event::Nothing
            | Event::StreamEnd
            | Event::StreamStart => {}
        }
    }
    Ok(found)
}

fn close(levels: &mut [Level]) {
    if let Some(level) = levels.last_mut() {
        level.key = None;
    }
}

fn section<'a>(found: &'a mut [Section], levels: &[Level]) -> Option<&'a mut Section> {
    let key = levels.first()?.key.as_ref()?;
    found.last_mut().filter(|section| section.key == key.at)
}

fn entry<'a>(found: &'a mut [Section], levels: &[Level]) -> Option<&'a mut Entry> {
    let _is_inside = levels.get(1)?.key.as_ref()?;
    section(found, levels)?.entries.last_mut()
}

fn open(found: &mut Vec<Section>, levels: &[Level], key: &Scalar) {
    if levels.len() == 1 {
        found.extend(
            SECTIONS
                .iter()
                .filter(|(_, name)| *name == key.text)
                .map(|(group, _)| Section {
                    entries: Vec::new(),
                    group,
                    is_flow: false,
                    key: key.at.clone(),
                }),
        );
    } else if let (2, Some(section)) = (levels.len(), section(found, levels)) {
        section.entries.push(Entry {
            item: key.at.clone(),
            name: key.text.clone(),
            options: Vec::new(),
            version: None,
        });
    } else if let Some(entry) = entry(found, levels) {
        entry.item.end = key.at.end;
    }
}

fn fill(found: &mut [Section], levels: &[Level], value: Scalar) {
    let path: Vec<&str> = levels
        .iter()
        .skip(2)
        .filter_map(|level| level.key.as_ref())
        .map(|key| key.text.as_str())
        .collect();
    let Some(entry) = entry(found, levels).filter(|_| !value.at.is_empty()) else {
        return;
    };
    entry.item.end = value.at.end;
    if matches!(*path, [] | ["version"]) {
        entry.version = Some(value);
    } else {
        entry
            .options
            .push(format!("{}: {}", path.join("."), value.text));
    }
}
