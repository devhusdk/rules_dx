use crate::list::{eol, indent, line_end, line_of, line_start, part, replace};
use crate::{DEV, Dependency, Error, Format, Manifest, NORMAL, New};
use dx_lockfiles::cabal::{Depend, package, spec_version};

#[derive(Clone, Copy, Debug)]
pub struct Cabal;

impl Format for Cabal {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        if new.group != NORMAL && new.group != DEV {
            return Err(Error::new(format!(
                "a cabal file has no group {:?}; use one of: dev",
                new.group
            )));
        }
        let is_dev = new.group == DEV;
        let requirement = readable(text, new.requirement)?;
        let found = depends(text)?;
        if let Some(old) = found
            .iter()
            .find(|entry| entry.dev == is_dev && entry.name == new.name)
        {
            return change(text, old, &requirement);
        }
        let first = found
            .iter()
            .find(|entry| entry.dev == is_dev)
            .ok_or_else(|| {
                Error::new(if is_dev {
                    "no test-suite has a build-depends field to add to"
                } else {
                    "no library or executable has a build-depends field to add to"
                })
            })?;
        let last = found
            .iter()
            .rfind(|entry| entry.field == first.field)
            .unwrap_or(first);
        let entry = format!("{} {requirement}", new.name);
        append(text, last, &entry)
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        let parts: Vec<&str> = requirement.split("&&").map(str::trim).collect();
        match *parts.as_slice() {
            [single] => single_bound(single, version),
            [lower, upper]
                if lower.starts_with(">=")
                    && upper.starts_with('<')
                    && !upper.starts_with("<=") =>
            {
                Some(format!("{lower} && <{}", next_major(version)?))
            }
            _ => None,
        }
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let dependencies = depends(text)?
            .into_iter()
            .map(|entry| Dependency {
                group: if entry.dev { DEV } else { NORMAL }.to_owned(),
                line: line_of(text, entry.item.start),
                name: entry.name,
                options: Vec::new(),
                requirement: entry.constraint,
            })
            .collect();
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let mut out = text.to_owned();
        let count = depends(text)?
            .iter()
            .filter(|entry| entry.name == name)
            .count();
        if count == 0 {
            return Err(Error::absent(name));
        }
        for _ in 0..count {
            let found = depends(&out)?;
            let Some(at) = found.iter().rposition(|entry| entry.name == name) else {
                break;
            };
            out = without(&out, &found, at)?;
        }
        Ok(out)
    }

    #[inline]
    fn requirement(&self, version: &str) -> String {
        format!("^>={version}")
    }

    #[inline]
    fn set_requirement(&self, text: &str, name: &str, requirement: &str) -> Result<String, Error> {
        let mut out = text.to_owned();
        let mut is_found = false;
        for entry in depends(text)?
            .iter()
            .rev()
            .filter(|entry| entry.name == name)
        {
            out = change(&out, entry, requirement)?;
            is_found = true;
        }
        if is_found {
            Ok(out)
        } else {
            Err(Error::absent(name))
        }
    }
}

fn append(text: &str, last: &Depend, entry: &str) -> Result<String, Error> {
    let line = eol(text);
    let start = line_start(text, last.item.start)?;
    let lead = part(text, start..last.item.start)?;
    let after = line_end(text, last.item.end)?;
    let tail = part(text, last.item.end..after)?.trim();
    let own_line = |added: &str| {
        if part(text, ..after)?.ends_with('\n') {
            replace(text, after..after, &format!("{added}{line}"))
        } else {
            Ok(format!("{text}{line}{added}"))
        }
    };
    if lead.trim() == "," && (tail.is_empty() || tail.starts_with("--")) {
        return own_line(&format!("{lead}{entry}"));
    }
    if lead.trim().is_empty() {
        let blank = indent(text, last.item.start)?;
        if tail.starts_with(',') {
            return own_line(&format!("{blank}{entry},"));
        }
        if tail.is_empty() || tail.starts_with("--") {
            let added = own_line(&format!("{blank}{entry}"))?;
            return replace(&added, last.item.end..last.item.end, ",");
        }
    }
    replace(text, last.item.end..last.item.end, &format!(", {entry}"))
}

fn change(text: &str, entry: &Depend, requirement: &str) -> Result<String, Error> {
    if part(text, entry.bound.clone())?.contains("--") {
        return Err(Error::at(
            line_of(text, entry.item.start),
            "the bound holds a comment",
        ));
    }
    let gap = if entry.constraint.is_empty() { " " } else { "" };
    replace(text, entry.bound.clone(), &format!("{gap}{requirement}"))
}

fn depends(text: &str) -> Result<Vec<Depend>, Error> {
    Ok(package(text)
        .map_err(|error| Error::new(error.to_string()))?
        .depends)
}

fn readable(text: &str, requirement: &str) -> Result<String, Error> {
    let Some(version) = requirement.strip_prefix("^>=") else {
        return Ok(requirement.to_owned());
    };
    let spec = spec_version(text).map_err(|error| Error::new(error.to_string()))?;
    if spec.is_some_and(|major| major >= 2) {
        return Ok(requirement.to_owned());
    }
    let next = next_major(version)
        .ok_or_else(|| Error::new(format!("{version:?} is not a version number")))?;
    Ok(format!(">={version} && <{next}"))
}

fn next_major(version: &str) -> Option<String> {
    let mut parts = version.split('.').map(str::parse::<u64>);
    let major = parts.next()?.ok()?;
    match parts.next() {
        Some(minor) => Some(format!("{major}.{}", minor.ok()?.checked_add(1)?)),
        None => Some(major.checked_add(1)?.to_string()),
    }
}

fn single_bound(bound: &str, version: &str) -> Option<String> {
    let (operator, number) = bound.split_at_checked(bound.find(|ch: char| ch.is_ascii_digit())?)?;
    let operator = operator.trim_end();
    if !matches!(operator, "^>=" | ">=" | "==") {
        return None;
    }
    if let Some(prefix) = number.strip_suffix(".*").filter(|_| operator == "==") {
        let kept: Vec<&str> = version.split('.').take(prefix.split('.').count()).collect();
        return Some(format!("=={}.*", kept.join(".")));
    }
    number
        .chars()
        .all(|ch| ch.is_ascii_digit() || ch == '.')
        .then(|| format!("{operator}{version}"))
}

fn without(text: &str, found: &[Depend], at: usize) -> Result<String, Error> {
    let Some(entry) = found.get(at) else {
        return Ok(text.to_owned());
    };
    let same_field =
        |other: Option<usize>| found.get(other?).filter(|other| other.field == entry.field);
    let previous = same_field(at.checked_sub(1));
    let next = same_field(at.checked_add(1));
    let is_only = previous.is_none() && next.is_none();
    let from = if is_only {
        entry.field
    } else {
        entry.item.start
    };
    let lines = line_start(text, from)?..line_end(text, entry.item.end)?;
    let lead = part(text, lines.start..from)?.trim();
    let tail = part(text, entry.item.end..lines.end)?.trim();
    let is_end = |rest: &str| rest.is_empty() || rest.starts_with("--");
    let has_comma = tail
        .strip_prefix(',')
        .is_some_and(|rest| is_end(rest.trim_start()));
    if (lead == "," && is_end(tail)) || (lead.is_empty() && (has_comma || is_only && is_end(tail)))
    {
        return replace(text, lines, "");
    }
    if let Some(next) = next {
        return replace(text, from..next.item.start, "");
    }
    let Some(previous) = previous else {
        return replace(text, from..entry.item.end, "");
    };
    if lead.is_empty() && is_end(tail) {
        let comma = part(text, previous.item.end..from)?
            .find(',')
            .unwrap_or_default();
        let comma = previous.item.end.saturating_add(comma);
        let out = replace(text, lines, "")?;
        return replace(&out, comma..comma.saturating_add(1), "");
    }
    replace(text, previous.item.end..entry.item.end, "")
}
