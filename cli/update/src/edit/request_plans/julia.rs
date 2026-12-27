use crate::edit::request::EditError;
use crate::edit::request::WidenVersion;
use dx_adopt::lock_hubs::manifest_of;
use toml_edit::Item;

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
