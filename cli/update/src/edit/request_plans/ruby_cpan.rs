use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use dx_lockfiles::cpanfile::{self, Requirement};

struct Literal<'a> {
    end: usize,
    start: usize,
    text: &'a str,
}

pub(crate) fn plan_gemfile(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Gem(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a gem version".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let hits: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|entry| {
            literals(entry.1)
                .first()
                .is_some_and(|left| left.text == package)
        })
        .map(|(idx, _)| idx)
        .collect();
    let index = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref index] => *index,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let Some(&line) = lines.get(index) else {
        return Err(unsupported("the gem line is missing"));
    };
    let requirements: Vec<Literal<'_>> = literals(line)
        .into_iter()
        .skip(1)
        .take_while(|left| {
            left.text.starts_with(['>', '<', '=', '~'])
                || left.text.starts_with(|ch: char| ch.is_ascii_digit())
        })
        .collect();
    let [ref requirement] = *requirements.as_slice() else {
        return Err(unsupported(
            "the gem line needs exactly one literal version requirement",
        ));
    };
    let number = requirement
        .text
        .trim_start_matches(['>', '<', '=', '~', ' ']);
    let operator = requirement
        .text
        .strip_suffix(number)
        .ok_or_else(|| unsupported("the requirement has no version"))?;
    let mut edited = lines.concat();
    let offset: usize = lines.iter().take(index).map(|left| left.len()).sum();
    edited.replace_range(
        offset.saturating_add(requirement.start)..offset.saturating_add(requirement.end),
        &format!("{operator}{new}"),
    );
    Ok(edited)
}

fn literals(line: &str) -> Vec<Literal<'_>> {
    let Some(rest) = line.trim_start().strip_prefix("gem ") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut cursor = line.len().saturating_sub(rest.len());
    loop {
        let Some(tail) = line.get(cursor..) else {
            return found;
        };
        let after = tail.trim_start_matches([' ', ',', '=', '>']);
        let start = line.len().saturating_sub(after.len());
        let Some(quote) = after
            .chars()
            .next()
            .filter(|cand| matches!(cand, '"' | '\''))
        else {
            return found;
        };
        let Some(close) = after.get(1..).and_then(|inner| inner.find(quote)) else {
            return found;
        };
        let Some(text) = after.get(1..close.saturating_add(1)) else {
            return found;
        };
        found.push(Literal {
            end: start.saturating_add(1).saturating_add(close),
            start: start.saturating_add(1),
            text,
        });
        cursor = start.saturating_add(close).saturating_add(2);
    }
}

pub(crate) fn plan_cpanfile(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Cpan(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a cpan version".to_owned(),
        });
    };
    let unsupported = |reason: String| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason,
    };
    let requirements =
        cpanfile::requirements(content).map_err(|error| unsupported(error.to_string()))?;
    let hits: Vec<&Requirement> = requirements
        .iter()
        .filter(|item| item.keyword == "requires" && item.module == package)
        .collect();
    let requirement = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [requirement] => requirement,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let declared = requirement
        .version
        .as_ref()
        .filter(|declared| declared.text.contains(|ch: char| ch.is_ascii_digit()))
        .ok_or_else(|| {
            unsupported("the requires statement needs a literal version requirement".to_owned())
        })?;
    let number = declared.text.trim_start_matches(['>', '<', '=', '!', ' ']);
    let mut edited = content.to_owned();
    edited.replace_range(
        declared.span.end.saturating_sub(number.len())..declared.span.end,
        &new.clone(),
    );
    Ok(edited)
}
