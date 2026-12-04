use super::{EditError, WidenVersion};

pub(in super) fn plan_cargo_toml(
    manifest: &str,
    content: &str,
    package: &str,
    version: &WidenVersion,
) -> Result<String, EditError> {
    let new = match *version {
        WidenVersion::Semver(ref parsed) => parsed.to_string(),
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
    let mut doc = content.parse::<toml_edit::DocumentMut>().map_err(|error| {
        EditError::UnsupportedManifest {
            manifest: manifest.to_owned(),
            reason: format!("manifest is not valid TOML: {error}"),
        }
    })?;
    let paths = cargo_dependency_table_paths(&doc);
    let mut matches: Vec<Vec<String>> = Vec::new();
    for path in &paths {
        let Some(table) = cargo_table_at(&doc, path) else {
            continue;
        };
        let Some(item) = table.get(package) else {
            continue;
        };
        match cargo_dep_shape(item) {
            CargoDepShape::Registry => matches.push(path.clone()),
            CargoDepShape::GitOrPath => {
                return Err(EditError::UnsupportedManifest {
                    manifest: manifest.to_owned(),
                    reason: format!(
                        "{package:?} is git/path-shaped; v1 widens registry versions only"
                    ),
                });
            }
            CargoDepShape::Workspace => {
                return Err(EditError::UnsupportedManifest {
                    manifest: manifest.to_owned(),
                    reason: format!(
                        "{package:?} inherits workspace version; v1 widens registry versions only"
                    ),
                });
            }
            CargoDepShape::NoVersion => {
                return Err(EditError::UnsupportedManifest {
                    manifest: manifest.to_owned(),
                    reason: format!("{package:?} has no version to widen"),
                });
            }
        }
    }
    match matches.len() {
        0 => Err(EditError::NotFound {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
        }),
        1 => {
            let table = matches
                .first()
                .and_then(|first| cargo_table_at_mut(&mut doc, first))
                .ok_or_else(|| EditError::UnsupportedManifest {
                    manifest: manifest.to_owned(),
                    reason: format!("{package:?} has no version to widen"),
                })?;
            cargo_set_version(table, package, &new).ok_or_else(|| {
                EditError::UnsupportedManifest {
                    manifest: manifest.to_owned(),
                    reason: format!("{package:?} has no version to widen"),
                }
            })?;
            Ok(doc.to_string())
        }
        count => Err(EditError::Ambiguous {
            manifest: manifest.to_owned(),
            package: package.to_owned(),
            count,
        }),
    }
}

pub(in super) enum CargoDepShape {
    Registry,
    GitOrPath,
    Workspace,
    NoVersion,
}

pub(in super) fn cargo_dep_shape(item: &toml_edit::Item) -> CargoDepShape {
    match *item {
        toml_edit::Item::Value(toml_edit::Value::String(_)) => CargoDepShape::Registry,
        toml_edit::Item::Value(toml_edit::Value::InlineTable(ref table)) => {
            cargo_inline_shape(table)
        }
        toml_edit::Item::Table(ref table) => cargo_table_shape(table),
        toml_edit::Item::None | toml_edit::Item::Value(_) | toml_edit::Item::ArrayOfTables(_) => {
            CargoDepShape::NoVersion
        }
    }
}

pub(in super) fn cargo_inline_shape(table: &toml_edit::InlineTable) -> CargoDepShape {
    if table.contains_key("git") || table.contains_key("path") {
        return CargoDepShape::GitOrPath;
    }
    if table
        .get("workspace")
        .is_some_and(|value| value.as_bool() == Some(true))
    {
        return CargoDepShape::Workspace;
    }
    match table.get("version") {
        Some(&toml_edit::Value::String(_)) => CargoDepShape::Registry,
        _ => CargoDepShape::NoVersion,
    }
}

pub(in super) fn cargo_table_shape(table: &toml_edit::Table) -> CargoDepShape {
    if table.contains_key("git") || table.contains_key("path") {
        return CargoDepShape::GitOrPath;
    }
    if table
        .get("workspace")
        .is_some_and(|item| item.as_bool() == Some(true))
    {
        return CargoDepShape::Workspace;
    }
    match table.get("version") {
        Some(&toml_edit::Item::Value(toml_edit::Value::String(_))) => CargoDepShape::Registry,
        _ => CargoDepShape::NoVersion,
    }
}

pub(in super) fn cargo_dependency_table_paths(doc: &toml_edit::DocumentMut) -> Vec<Vec<String>> {
    let mut paths: Vec<Vec<String>> = Vec::new();
    for name in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if doc.get(name).is_some_and(toml_edit::Item::is_table) {
            paths.push(vec![name.to_owned()]);
        }
    }
    if doc
        .get("workspace")
        .and_then(|item| item.as_table())
        .is_some_and(|workspace| {
            workspace
                .get("dependencies")
                .is_some_and(toml_edit::Item::is_table)
        })
    {
        paths.push(vec!["workspace".to_owned(), "dependencies".to_owned()]);
    }
    if let Some(targets) = doc.get("target").and_then(|item| item.as_table()) {
        for (target_name, target_item) in targets {
            let Some(target_table) = target_item.as_table() else {
                continue;
            };
            for kind in ["dependencies", "dev-dependencies", "build-dependencies"] {
                if target_table
                    .get(kind)
                    .is_some_and(toml_edit::Item::is_table)
                {
                    paths.push(vec![
                        "target".to_owned(),
                        target_name.to_owned(),
                        kind.to_owned(),
                    ]);
                }
            }
        }
    }
    if let Some(patch) = doc.get("patch").and_then(|item| item.as_table()) {
        for (source, _) in patch {
            paths.push(vec!["patch".to_owned(), source.to_owned()]);
        }
    }
    paths
}

pub(in super) fn cargo_table_at<'doc>(
    doc: &'doc toml_edit::DocumentMut,
    path: &[String],
) -> Option<&'doc toml_edit::Table> {
    let mut item = doc.as_item();
    for key in path {
        item = item.as_table()?.get(key)?;
    }
    item.as_table()
}

pub(in super) fn cargo_table_at_mut<'doc>(
    doc: &'doc mut toml_edit::DocumentMut,
    path: &[String],
) -> Option<&'doc mut toml_edit::Table> {
    let mut item = doc.as_item_mut();
    for key in path {
        let table = item.as_table_mut()?;
        item = table.get_mut(key)?;
    }
    item.as_table_mut()
}

pub(in super) fn cargo_set_version(table: &mut toml_edit::Table, package: &str, new: &str) -> bool {
    let Some(item) = table.get_mut(package) else {
        return false;
    };
    match *item {
        toml_edit::Item::Value(toml_edit::Value::String(ref mut formatted)) => {
            let decor = formatted.decor().clone();
            *formatted = toml_edit::Formatted::new(new.to_owned());
            *formatted.decor_mut() = decor;
            true
        }
        toml_edit::Item::Value(toml_edit::Value::InlineTable(ref mut inline)) => {
            let Some(&mut toml_edit::Value::String(ref mut formatted)) = inline.get_mut("version")
            else {
                return false;
            };
            let decor = formatted.decor().clone();
            *formatted = toml_edit::Formatted::new(new.to_owned());
            *formatted.decor_mut() = decor;
            true
        }
        toml_edit::Item::Table(ref mut inner) => {
            let Some(&mut toml_edit::Item::Value(toml_edit::Value::String(ref mut formatted))) =
                inner.get_mut("version")
            else {
                return false;
            };
            let decor = formatted.decor().clone();
            *formatted = toml_edit::Formatted::new(new.to_owned());
            *formatted.decor_mut() = decor;
            true
        }
        toml_edit::Item::None | toml_edit::Item::Value(_) | toml_edit::Item::ArrayOfTables(_) => {
            false
        }
    }
}
