use dx_error::DxError;

use crate::edit::request::plans::{JsonScan, NPM_SECTIONS, paket_tokens};
use core::slice::SliceIndex;

fn line_ending(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

pub(in super) fn insert_cargo_dependency(
    content: &str,
    package: &str,
    version: &str,
) -> Result<String, DxError> {
    let mut doc = content
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| DxError::failure(format!("manifest is not valid TOML: {error}")))?;
    let item = doc.entry("dependencies").or_insert_with(toml_edit::table);
    let Some(table) = item.as_table_mut() else {
        return Err(DxError::failure("[dependencies] is not a table"));
    };
    if table.contains_key(package) {
        return Err(DxError::failure(format!(
            "{package:?} is already in [dependencies]"
        )));
    }
    let keys: Vec<String> = table.iter().map(|(key, _)| key.to_owned()).collect();
    let sorted = keys
        .windows(2)
        .all(|pair| matches!(pair, [left, right] if left <= right));
    drop(table.insert(package, toml_edit::value(version)));
    if sorted && !keys.is_empty() {
        table.sort_values();
    }
    let out = doc.to_string();
    let reparsed = out
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| DxError::failure(format!("edit did not round-trip: {error}")))?;
    let kept = reparsed
        .get("dependencies")
        .and_then(|deps| deps.get(package))
        .and_then(|dep| dep.as_str())
        == Some(version);
    if !kept {
        return Err(DxError::failure("edit did not round-trip"));
    }
    Ok(out)
}

pub(in super) fn insert_npm_dependency(
    content: &str,
    package: &str,
    version: &str,
) -> Result<String, DxError> {
    let bad = |_| DxError::failure("manifest is not valid JSON");
    let root: serde_json::Value = serde_json::from_str(content).map_err(bad)?;
    let Some(root_object) = root.as_object() else {
        return Err(DxError::failure("manifest root is not an object"));
    };
    let eol = line_ending(content);
    let key = serde_json::to_string(package).map_err(bad)?;
    let value = serde_json::to_string(version).map_err(bad)?;
    let mut scan = JsonScan {
        text: content,
        at: 0,
    };
    scan.skip_ws();
    let root_open = scan.at;
    let members = scan
        .members()
        .map_err(|error| DxError::failure(format!("manifest is not valid JSON: {error}")))?;
    let root_close = scan.at;
    let Some(&(_, last_root_value)) = members.last() else {
        return Err(DxError::failure("manifest root has no members"));
    };
    let unit = line_indent(content, last_root_value)?;
    let multiline = part(content, root_open..root_close)?.contains('\n');
    let out = if let Some(&(_, at)) = members
        .iter()
        .find(|&&(ref name, _)| name == "dependencies")
    {
        if !part(content, at..)?.starts_with('{') {
            return Err(DxError::failure("dependency section is not an object"));
        }
        scan.at = at;
        let entries = scan
            .members()
            .map_err(|error| DxError::failure(format!("manifest is not valid JSON: {error}")))?;
        let close = scan.at;
        if let Some(&(_, last)) = entries.last() {
            scan.at = last;
            scan.skip_value().map_err(|error| {
                DxError::failure(format!("manifest is not valid JSON: {error}"))
            })?;
            let end = scan.at;
            let entry = if part(content, at..close)?.contains('\n') {
                format!(",{eol}{}{key}: {value}", line_indent(content, last)?)
            } else {
                format!(", {key}: {value}")
            };
            splice(content, end, &entry)?
        } else {
            let parent = line_indent(content, at)?;
            let entry = if multiline {
                format!("{{{eol}{parent}{unit}{key}: {value}{eol}{parent}}}")
            } else {
                format!("{{ {key}: {value} }}")
            };
            format!(
                "{}{entry}{}",
                part(content, ..at)?,
                part(content, close.saturating_add(1)..)?
            )
        }
    } else {
        let section = if multiline {
            format!("\"dependencies\": {{{eol}{unit}{unit}{key}: {value}{eol}{unit}}}")
        } else {
            format!("\"dependencies\": {{ {key}: {value} }}")
        };
        let before_dev = members
            .iter()
            .position(|&(ref name, _)| name == "devDependencies")
            .filter(|index| *index > 0);
        let after = before_dev
            .and_then(|index| members.get(index.saturating_sub(1)))
            .map_or(last_root_value, |member| member.1);
        scan.at = after;
        scan.skip_value()
            .map_err(|error| DxError::failure(format!("manifest is not valid JSON: {error}")))?;
        let end = scan.at;
        let entry = if multiline {
            format!(",{eol}{unit}{section}")
        } else {
            format!(", {section}")
        };
        splice(content, end, &entry)?
    };
    verify_npm_edit(&out, root_object, package, version)?;
    Ok(out)
}

fn verify_npm_edit(
    out: &str,
    root_object: &serde_json::Map<String, serde_json::Value>,
    package: &str,
    version: &str,
) -> Result<(), DxError> {
    let reparsed: serde_json::Value = serde_json::from_str(out)
        .map_err(|error| DxError::failure(format!("edit did not round-trip: {error}")))?;
    let mut expected = root_object.clone();
    let deps = expected
        .entry("dependencies")
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    if let Some(table) = deps.as_object_mut() {
        drop(table.insert(
            package.to_owned(),
            serde_json::Value::String(version.to_owned()),
        ));
    }
    if reparsed != serde_json::Value::Object(expected) {
        return Err(DxError::failure("edit did not round-trip"));
    }
    let declared = NPM_SECTIONS
        .iter()
        .filter(|section| {
            reparsed
                .get(**section)
                .and_then(|entries| entries.get(package))
                .is_some()
        })
        .count();
    if declared != 1 {
        return Err(DxError::failure("edit did not round-trip"));
    }
    Ok(())
}

fn line_indent(content: &str, at: usize) -> Result<&str, DxError> {
    let before = part(content, ..at)?;
    let line = before.rsplit_once('\n').map_or(before, |(_, line)| line);
    leading_whitespace(line)
}

fn leading_whitespace(line: &str) -> Result<&str, DxError> {
    line.strip_suffix(line.trim_start())
        .ok_or_else(|| DxError::failure("line has no indent prefix"))
}

fn part<R>(content: &str, range: R) -> Result<&str, DxError>
where
    R: SliceIndex<str, Output = str>,
{
    content
        .get(range)
        .ok_or_else(|| DxError::failure("edit offset is out of range"))
}

fn splice(content: &str, at: usize, text: &str) -> Result<String, DxError> {
    let mut out = String::with_capacity(content.len().saturating_add(text.len()));
    out.push_str(part(content, ..at)?);
    out.push_str(text);
    out.push_str(part(content, at..)?);
    Ok(out)
}

pub(in super) fn insert_paket_dependency(
    content: &str,
    package: &str,
    version: &str,
) -> Result<String, DxError> {
    let mut anchor = None;
    let mut fallback = None;
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        let start = offset;
        offset = offset.saturating_add(line.len());
        let tokens = paket_tokens(line);
        let Some(&(_, _, kind)) = tokens.first() else {
            continue;
        };
        if kind.eq_ignore_ascii_case("group") {
            break;
        }
        if kind.eq_ignore_ascii_case("nuget") {
            anchor = Some((start, line));
        } else {
            fallback = Some((start, line));
        }
    }
    let Some((start, line)) = anchor.or(fallback) else {
        return Err(DxError::failure("no main-group declaration to add after"));
    };
    let eol = line_ending(content);
    let line_indent = leading_whitespace(line)?;
    let end = start.saturating_add(line.len());
    let mut entry = String::new();
    if !line.ends_with('\n') {
        entry.push_str(eol);
    }
    let indent = if anchor.is_some() { line_indent } else { "" };
    if anchor.is_none() {
        entry.push_str(eol);
    }
    entry.extend([indent, "nuget ", package, " ", version, eol]);
    splice(content, end, &entry)
}

pub(in super) fn insert_pyproject_dependency(
    content: &str,
    package: &str,
    version: &str,
) -> Result<String, DxError> {
    let mut doc = content
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| DxError::failure(format!("manifest is not valid TOML: {error}")))?;
    let project = doc
        .get_mut("project")
        .and_then(toml_edit::Item::as_table_like_mut)
        .ok_or_else(|| DxError::failure("no [project] table"))?;
    let item = project
        .entry("dependencies")
        .or_insert_with(|| toml_edit::value(toml_edit::Array::new()));
    let Some(array) = item.as_array_mut() else {
        return Err(DxError::failure("[project].dependencies is not an array"));
    };
    let requirement = format!("{package}>={version}");
    let multiline = array.iter().any(|value| {
        value
            .decor()
            .prefix()
            .and_then(|prefix| prefix.as_str())
            .is_some_and(|prefix| prefix.contains('\n'))
    });
    if multiline {
        let indent = array
            .iter()
            .last()
            .and_then(|value| value.decor().prefix())
            .and_then(|prefix| prefix.as_str())
            .unwrap_or("\n    ")
            .to_owned();
        let mut value = toml_edit::Value::from(requirement.as_str());
        value.decor_mut().set_prefix(indent);
        array.push_formatted(value);
    } else {
        array.push(requirement.as_str());
    }
    let out = doc.to_string();
    let kept = out
        .parse::<toml_edit::DocumentMut>()
        .ok()
        .and_then(|reread| {
            reread
                .get("project")
                .and_then(|table| table.get("dependencies"))
                .and_then(|deps| deps.as_array())
                .map(|entries| {
                    entries
                        .iter()
                        .any(|entry| entry.as_str() == Some(requirement.as_str()))
                })
        })
        .unwrap_or(false);
    if !kept {
        return Err(DxError::failure("edit did not round-trip"));
    }
    Ok(out)
}

pub(in super) fn insert_gem(content: &str, package: &str, version: &str) -> Result<String, DxError> {
    let mut parts = version.split('.');
    let requirement = match (parts.next(), parts.next()) {
        (Some(major), Some(minor)) => format!("{major}.{minor}"),
        (Some(major), None) => major.to_owned(),
        _ => return Err(DxError::failure("empty gem version")),
    };
    let eol = line_ending(content);
    let mut at = content.len();
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        offset = offset.saturating_add(line.len());
        if line.starts_with("gem ") {
            at = offset;
        }
    }
    let mut entry = String::new();
    if at == content.len() && !content.is_empty() && !content.ends_with('\n') {
        entry.push_str(eol);
    }
    entry.extend([
        "gem \"",
        package,
        "\", \"~> ",
        requirement.as_str(),
        "\"",
        eol,
    ]);
    if at < content.len() && !part(content, ..at)?.ends_with('\n') {
        entry.insert_str(0, eol);
    }
    splice(content, at, &entry)
}
