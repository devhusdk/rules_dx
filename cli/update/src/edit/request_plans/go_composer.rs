use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use dx_gomod::GoEditError;

pub(crate) fn plan_go_mod(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref semver) => format!("v{semver}"),
        WidenVersion::GitTag(_)
        | WidenVersion::GitCommit(_)
        | WidenVersion::Gem(_)
        | WidenVersion::Cpan(_)
        | WidenVersion::Opam(_)
        | WidenVersion::Release(_)
        | WidenVersion::Digest(_) => {
            return Err(EditError::UnsupportedManifest {
                manifest: manifest.to_owned(),
                reason: "expected exact semver".to_owned(),
            });
        }
    };
    let manifest_owned = manifest.to_owned();
    dx_gomod::set_require_version(content, package, &new).map_err(|error| match error {
        GoEditError::NotFound => EditError::NotFound {
            manifest: manifest_owned,
            package: package.to_owned(),
        },
        GoEditError::Ambiguous(count) => EditError::Ambiguous {
            manifest: manifest_owned,
            package: package.to_owned(),
            count,
        },
        GoEditError::Invalid(reason) => EditError::UnsupportedManifest {
            manifest: manifest_owned,
            reason,
        },
    })
}

pub(crate) fn plan_composer_json(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let WidenVersion::Gem(ref new) = *version else {
        return Err(EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: "expected a composer version".to_owned(),
        });
    };
    let unsupported = |reason: &str| EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: reason.to_owned(),
    };
    let json: serde_json::Value =
        serde_json::from_str(content).map_err(|error| unsupported(&error.to_string()))?;
    let sections: Vec<&str> = ["require", "require-dev"]
        .into_iter()
        .filter(|section| {
            json.get(*section)
                .and_then(|text| text.get(package))
                .is_some()
        })
        .collect();
    let section = match *sections.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [section] => section,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let constraint = json
        .get(section)
        .and_then(|text| text.get(package))
        .and_then(|value| value.as_str())
        .ok_or_else(|| unsupported("the constraint is not a string"))?;
    let number = constraint.trim_start_matches(['^', '~', '>', '<', '=', ' ']);
    let literal = number.strip_prefix('v').unwrap_or(number);
    let single = !literal.is_empty()
        && literal
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()));
    if !single {
        return Err(unsupported(
            "the constraint needs exactly one literal version",
        ));
    }
    let operator = constraint
        .strip_suffix(number)
        .ok_or_else(|| unsupported("the constraint has no version"))?;
    let key_start = content
        .find(&format!("\"{section}\""))
        .and_then(|at| {
            let rest = content.get(at..)?;
            let open = at.saturating_add(rest.find('{')?);
            Some(open)
        })
        .ok_or_else(|| unsupported("cannot find the section"))?;
    let section_end = content
        .get(key_start..)
        .ok_or_else(|| unsupported("cannot find the section"))?
        .find('}')
        .map_or(content.len(), |end| key_start.saturating_add(end));
    let key = format!("\"{package}\"");
    let found = content
        .get(key_start..section_end)
        .ok_or_else(|| unsupported("cannot find the section"))?
        .find(&key)
        .ok_or_else(|| unsupported("cannot find the package in its section"))?;
    let after_key = key_start.saturating_add(found).saturating_add(key.len());
    let value_start = after_key
        + content
            .get(after_key..section_end)
            .and_then(|value| value.find('"'))
            .ok_or_else(|| unsupported("cannot find the constraint"))?
        + 1;
    let value_end = value_start.saturating_add(constraint.len());
    if content.get(value_start..value_end) != Some(constraint) {
        return Err(unsupported("the constraint has escapes"));
    }
    let mut edited = content.to_owned();
    edited.replace_range(value_start..value_end, &format!("{operator}{new}"));
    Ok(edited)
}
