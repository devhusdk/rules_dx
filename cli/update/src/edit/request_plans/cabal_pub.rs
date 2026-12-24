use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use dx_lockfiles::cabal;
use dx_semver::Version;

pub(crate) fn plan_cabal(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Gem(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a cabal version".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let hits: Vec<_> = cabal::package(content)
        .map_err(|error| unsupported(&error.to_string()))?
        .depends
        .into_iter()
        .filter(|depend| depend.name == package)
        .collect();
    let depend = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref depend] => depend,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let bound = content
        .get(depend.bound.clone())
        .ok_or_else(|| unsupported("the bound is out of range"))?;
    if bound.contains("--") {
        return Err(unsupported("the bound holds a comment"));
    }
    let parts: Vec<&str> = bound.split("&&").map(str::trim).collect();
    let replaced = match *parts.as_slice() {
        [single] => single_bound(single, new),
        [lower, upper]
            if lower.starts_with(">=") && upper.starts_with('<') && !upper.starts_with("<=") =>
        {
            let major = next_major(new)
                .ok_or_else(|| unsupported("the new version is not dotted numbers"))?;
            Some(format!("{lower} && <{major}"))
        }
        _ => None,
    };
    let Some(present) = replaced else {
        return Err(unsupported(
            "the bound needs to be one of ^>=X, >=X, ==X, ==X.* or >=X && <Y",
        ));
    };
    let mut edited = content.to_owned();
    edited.replace_range(depend.bound.clone(), &present);
    Ok(edited)
}

fn single_bound(bound: &str, new: &str) -> Option<String> {
    let number_at = bound.find(|ch: char| ch.is_ascii_digit())?;
    let (operator, number) = bound.split_at(number_at);
    if !matches!(operator, "^>=" | ">=" | "==") {
        return None;
    }
    match number.strip_suffix(".*") {
        Some(prefix) if operator == "==" => {
            let keep = prefix.split('.').count();
            let cut: Vec<&str> = new.split('.').take(keep).collect();
            Some(format!("=={}.*", cut.join(".")))
        }
        None if number.chars().all(|ch| ch.is_ascii_digit() || ch == '.') => {
            Some(format!("{operator}{new}"))
        }
        Some(_) | None => None,
    }
}

fn next_major(version: &str) -> Option<String> {
    let parsed = Version::parse(version).ok()?;
    Some(if parsed.parts() == 1 {
        format!("{}", parsed.major() + 1)
    } else {
        format!("{}.{}", parsed.major(), parsed.minor() + 1)
    })
}

pub(crate) fn plan_pubspec(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Semver(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected exact semver".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let mut section = "";
    let mut offset = 0usize;
    let mut hits = Vec::new();
    for line in content.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        let trimmed = text.trim_start();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if text.len() == trimmed.len() {
                section = trimmed.split(':').next().unwrap_or("").trim();
            } else if matches!(section, "dependencies" | "dev_dependencies") {
                let entry = trimmed
                    .strip_prefix(package)
                    .and_then(|rest| rest.strip_prefix(':'));
                if let Some(value) = entry {
                    hits.push((
                        offset
                            .saturating_add(text.len())
                            .saturating_sub(value.len()),
                        value,
                    ));
                }
            }
        }
        offset = offset.saturating_add(line.len());
    }
    let (at, value) = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref hit] => *hit,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let constraint = value
        .split_once(" #")
        .map_or(value, |(constraint, _)| constraint);
    let lead = constraint
        .len()
        .saturating_sub(constraint.trim_start().len());
    let body = constraint.trim();
    let (quote, inner) = match body.chars().next() {
        Some(query @ ('"' | '\'')) => body
            .strip_prefix(query)
            .and_then(|rest| rest.strip_suffix(query))
            .map_or_else(|| (String::new(), body), |inner| (query.to_string(), inner)),
        _ => (String::new(), body),
    };
    let replaced = pubspec_replacement(inner, &new.to_string());
    let Some(present) = replaced else {
        return Err(unsupported(
            "the dependency needs a scalar `^x.y.z`, `x.y.z` or `>=x.y.z <a.b.c` constraint",
        ));
    };
    let mut edited = content.to_owned();
    let start = at.saturating_add(lead);
    edited.replace_range(
        start..start.saturating_add(body.len()),
        &format!("{quote}{present}{quote}"),
    );
    Ok(edited)
}

fn pubspec_replacement(inner: &str, new: &str) -> Option<String> {
    match inner.strip_prefix('^') {
        Some(plain) => plain
            .chars()
            .next()
            .filter(char::is_ascii_digit)
            .map(|_| format!("^{new}")),
        None if inner.starts_with(|ch: char| ch.is_ascii_digit()) && !inner.contains(' ') => {
            Some(new.to_owned())
        }
        None => {
            let range = inner.strip_prefix(">=")?;
            let upper = range.split_once(' ').map_or("", |(_, upper)| upper);
            Some(if upper.is_empty() {
                format!(">={new}")
            } else {
                format!(">={new} {upper}")
            })
        }
    }
}
