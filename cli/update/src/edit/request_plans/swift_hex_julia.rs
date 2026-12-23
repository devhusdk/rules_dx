use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use dx_adopt::lock_hubs::manifest_of;
use dx_lockfiles::package_resolved::url_name;
use toml_edit::Item;

pub(crate) fn plan_package_swift(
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
    let mut hits = Vec::new();
    let mut from = 0;
    while let Some(found) = content.get(from..).and_then(|rest| rest.find(".package(")) {
        let start = from.saturating_add(found);
        let end = content
            .get(start..)
            .and_then(|rest| rest.find(')'))
            .map_or(content.len(), |num| start.saturating_add(num));
        from = end.max(start.saturating_add(1));
        let Some(call) = content.get(start..end) else {
            continue;
        };
        let Some(url) = swift_string_after(call, "url:") else {
            continue;
        };
        let location = url_name(url.0);
        let declared = if package.contains('/') {
            location.as_str()
        } else {
            location.rsplit('/').next().unwrap_or("")
        };
        if declared.eq_ignore_ascii_case(package) {
            hits.push((start, call));
        }
    }
    let (start, call) = match *hits.as_slice() {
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
    if ["branch:", "revision:", "path:"]
        .iter()
        .any(|label| call.contains(label))
    {
        return Err(unsupported(
            "the package is pinned by branch, revision or path, not a version",
        ));
    }
    let Some((_, at, len)) = ["from:", "exact:"]
        .iter()
        .find_map(|label| swift_string_after(call, label))
    else {
        return Err(unsupported(
            "the package needs a `from:` or `exact:` version requirement",
        ));
    };
    let mut edited = content.to_owned();
    edited.replace_range(
        start.saturating_add(at)..start.saturating_add(at).saturating_add(len),
        &new.to_string(),
    );
    Ok(edited)
}

fn swift_string_after<'a>(call: &'a str, label: &str) -> Option<(&'a str, usize, usize)> {
    let rest = call
        .find(label)
        .map(|num| num.saturating_add(label.len()))?;
    let after = call.get(rest..)?;
    let (lead, _) = after.split_once('"')?;
    if !lead.trim().is_empty() {
        return None;
    }
    let open = rest.saturating_add(lead.len()).saturating_add(1);
    let len = call.get(open..)?.find('"')?;
    Some((call.get(open..open.saturating_add(len))?, open, len))
}

pub(crate) fn plan_mix_exs(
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
    let head = format!("{{:{package},");
    let mut offset = 0usize;
    let mut hits = Vec::new();
    for line in content.split_inclusive('\n') {
        if !line.trim_start().starts_with('#') {
            let mut from = 0usize;
            while let Some(found) = line.get(from..).and_then(|rest| rest.find(&head)) {
                hits.push(
                    offset
                        .saturating_add(from)
                        .saturating_add(found)
                        .saturating_add(head.len()),
                );
                from = from.saturating_add(found.saturating_add(head.len()));
            }
        }
        offset = offset.saturating_add(line.len());
    }
    let at = match *hits.as_slice() {
        [] => {
            return Err(EditError::NotFound {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
            });
        }
        [ref at] => *at,
        ref many => {
            return Err(EditError::Ambiguous {
                manifest: manifest.to_owned(),
                package: package.to_owned(),
                count: many.len(),
            });
        }
    };
    let unsupported = || EditError::UnsupportedManifest {
        manifest: manifest.to_owned(),
        reason: "the dependency needs one literal requirement such as \"~> 1.2\"".to_owned(),
    };
    let rest = content.get(at..).ok_or_else(unsupported)?;
    let lead = rest.len().saturating_sub(rest.trim_start().len());
    let literal = rest
        .trim_start()
        .strip_prefix('"')
        .ok_or_else(unsupported)?;
    let (requirement, _) = literal.split_once('"').ok_or_else(unsupported)?;
    let number = requirement.trim_start_matches(['~', '>', '<', '=', ' ']);
    let operator = requirement.strip_suffix(number).ok_or_else(unsupported)?;
    let single = number.starts_with(|ch: char| ch.is_ascii_digit()) && !number.contains([' ', ',']);
    if !single {
        return Err(unsupported());
    }
    let start = at.saturating_add(lead).saturating_add(1);
    let mut edited = content.to_owned();
    edited.replace_range(
        start..start.saturating_add(requirement.len()),
        &format!("{operator}{new}"),
    );
    Ok(edited)
}

pub(crate) fn plan_julia_project(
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
    let julia_manifest = manifest_of("julia")?;
    let mut doc: toml_edit::DocumentMut = content
        .parse()
        .map_err(|error| unsupported(&format!("invalid {julia_manifest}: {error}")))?;
    let declared = doc
        .get("deps")
        .and_then(Item::as_table_like)
        .is_some_and(|deps| deps.contains_key(package));
    if !declared {
        return Err(EditError::NotFound {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
        });
    }
    let value = match doc
        .get("compat")
        .and_then(Item::as_table_like)
        .and_then(|compat| compat.get(package))
    {
        None => new.to_string(),
        Some(old) => {
            let current = old
                .as_str()
                .ok_or_else(|| unsupported("the compat entry is not a string"))?
                .trim();
            if current.contains(',') {
                return Err(unsupported("the compat entry lists several ranges"));
            }
            match current.chars().next() {
                Some(prefix @ ('=' | '~')) => format!("{prefix}{new}"),
                Some('^' | '0'..='9') => new.to_string(),
                _ => return Err(unsupported("the compat entry is not a plain version")),
            }
        }
    };
    if doc.get("compat").is_none() {
        drop(doc.insert("compat", toml_edit::table()));
    }
    let compat = doc
        .get_mut("compat")
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| unsupported("compat is not a table"))?;
    match compat.get_mut(package) {
        Some(item) => {
            let decor = item
                .as_value()
                .map(|decor_value| decor_value.decor().clone());
            let mut replaced = toml_edit::value(value);
            if let (Some(kept_decor), Some(value_value)) = (decor, replaced.as_value_mut()) {
                *value_value.decor_mut() = kept_decor;
            }
            *item = replaced;
        }
        None => {
            drop(compat.insert(package, toml_edit::value(value)));
        }
    }
    Ok(doc.to_string())
}
