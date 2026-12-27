use crate::list::{eol, indent, line_end, line_start, part, replace};
use crate::{DEV, Dependency, Error, Format, Manifest, NORMAL, New, keep_operator};
use core::ops::Range;
use dx_lockfiles::opam;

#[derive(Clone, Copy, Debug)]
pub struct Opam;

const DEPENDS: &str = "depends";

impl Format for Opam {
    #[inline]
    fn add(&self, text: &str, new: &New<'_>) -> Result<String, Error> {
        if new.group != NORMAL && new.group != DEV {
            return Err(Error::new(format!(
                "an opam file has no group {:?}; use one of: dev",
                new.group
            )));
        }
        let found = depends(text)?;
        if found.iter().any(|entry| entry.name == new.name) {
            return self.set_requirement(text, new.name, new.requirement);
        }
        let filter = if new.group == DEV { "with-test & " } else { "" };
        let entry = format!("{:?} {{{filter}{}}}", new.name, bound(new.requirement));
        let line = eol(text);
        let Some(value) = opam::field_range(text, DEPENDS).map_err(|error| invalid(&error))? else {
            let gap = if text.is_empty() || text.ends_with('\n') {
                ""
            } else {
                line
            };
            return Ok(format!(
                "{text}{gap}{DEPENDS}: [{line}  {entry}{line}]{line}"
            ));
        };
        if !part(text, value.clone())?.starts_with('[') {
            let old = part(text, value.clone())?;
            return replace(
                text,
                value,
                &format!("[{line}  {old}{line}  {entry}{line}]"),
            );
        }
        let close = value.end.saturating_sub(1);
        let Some(last) = found.last() else {
            return replace(text, close..close, &format!("{line}  {entry}{line}"));
        };
        if part(text, line_start(text, last.item.start)?..last.item.start)?
            .trim()
            .is_empty()
        {
            let lead = indent(text, last.item.start)?;
            let at = line_end(text, last.item.end)?;
            if at <= close {
                return replace(text, at..at, &format!("{lead}{entry}{line}"));
            }
            return replace(
                text,
                last.item.end..last.item.end,
                &format!("{line}{lead}{entry}"),
            );
        }
        replace(text, last.item.end..last.item.end, &format!(" {entry}"))
    }

    #[inline]
    fn moved(&self, requirement: &str, version: &str) -> Option<String> {
        keep_operator(requirement, version)
            .filter(|_| requirement.starts_with(['=', '<', '>', '!']))
    }

    #[inline]
    fn read(&self, text: &str) -> Result<Manifest, Error> {
        let dependencies = depends(text)?
            .into_iter()
            .map(|entry| {
                let bounds: Vec<String> = entry
                    .bounds
                    .iter()
                    .filter_map(|bound| text.get(bound.clone()))
                    .map(|bound| bound.replace('"', ""))
                    .collect();
                let rest = part(text, entry.condition.clone().unwrap_or_default())?;
                let is_plain = bounds.len() == 1 && rest.replace('"', "") == bounds.concat();
                Ok(Dependency {
                    group: if entry.dev { DEV } else { NORMAL }.to_owned(),
                    line: entry.line,
                    name: entry.name,
                    options: (!is_plain && !entry.filter.is_empty())
                        .then_some(entry.filter)
                        .into_iter()
                        .collect(),
                    requirement: bounds.join(" "),
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Manifest { dependencies })
    }

    #[inline]
    fn remove(&self, text: &str, name: &str) -> Result<String, Error> {
        let mut out = text.to_owned();
        let mut is_found = false;
        for entry in depends(text)?
            .iter()
            .rev()
            .filter(|entry| entry.name == name)
        {
            is_found = true;
            out = without(&out, entry)?;
        }
        if is_found {
            Ok(out)
        } else {
            Err(Error::absent(name))
        }
    }

    #[inline]
    fn requirement(&self, version: &str) -> String {
        format!(">= {version}")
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
            is_found = true;
            let new = bound(requirement);
            out = match (entry.bounds.as_slice(), &entry.condition) {
                ([old], _) => replace(&out, old.clone(), &new)?,
                ([], Some(condition)) => {
                    replace(&out, condition.end..condition.end, &format!(" & {new}"))?
                }
                ([], None) => replace(&out, entry.item.clone(), &format!("{name:?} {{{new}}}"))?,
                _ => {
                    return Err(Error::at(
                        entry.line,
                        format!("{name:?} has more than one version"),
                    ));
                }
            };
        }
        if is_found {
            Ok(out)
        } else {
            Err(Error::absent(name))
        }
    }
}

fn bound(requirement: &str) -> String {
    let number = requirement.trim_start_matches(['=', '<', '>', '!', ' ']);
    let operator = requirement.strip_suffix(number).unwrap_or_default().trim();
    format!("{operator} {number:?}")
}

fn depends(text: &str) -> Result<Vec<opam::Dependency>, Error> {
    opam::dependencies(text, DEPENDS).map_err(|error| invalid(&error))
}

fn invalid(error: &dx_lockfiles::Error) -> Error {
    Error::new(error.to_string())
}

fn without(text: &str, entry: &opam::Dependency) -> Result<String, Error> {
    let Range { start, end } = entry.item;
    let is_joint = |ch: char| matches!(ch, '&' | '|' | '(');
    let after = part(text, end..)?;
    if part(text, ..start)?.trim_end().ends_with(is_joint)
        || after.trim_start().starts_with(['&', '|'])
    {
        return Err(Error::at(
            entry.line,
            format!("{:?} is part of a choice; edit it by hand", entry.name),
        ));
    }
    if part(text, ..start)?.trim_end().ends_with(':') {
        return replace(text, start..end, "[]");
    }
    let line = line_start(text, start)?;
    let tail = part(text, end..line_end(text, end)?)?.trim();
    if part(text, line..start)?.trim().is_empty() && (tail.is_empty() || tail.starts_with('#')) {
        return replace(text, line..line_end(text, end)?, "");
    }
    let blank = after
        .len()
        .saturating_sub(after.trim_start_matches(' ').len());
    if blank > 0 {
        return replace(text, start..end.saturating_add(blank), "");
    }
    let kept = part(text, ..start)?.trim_end_matches(' ').len();
    replace(text, kept..end, "")
}
