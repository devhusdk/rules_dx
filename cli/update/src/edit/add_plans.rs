use core::fmt::Write as _;
use dx_error::DxError;
use dx_lockfiles::paket;
use dx_merge::block::eol;

use crate::edit::request::plans::{JsonScan, NPM_SECTIONS};
use core::slice::SliceIndex;
use serde_json::Map;
use serde_json::Value;
use toml_edit::Array;
use toml_edit::Item;

const GEMFILE_BLOCKS: [&str; 9] = [
    "begin", "case", "class", "def", "do", "for", "module", "until", "while",
];
const GEMFILE_CALLS: [&str; 4] = ["gem", "gemspec", "ruby", "source"];
const GEMFILE_CONDITIONS: [&str; 2] = ["if", "unless"];
const GEMFILE_OPENERS: [&str; 9] = [
    "git",
    "github",
    "group",
    "if",
    "install_if",
    "path",
    "platform",
    "platforms",
    "unless",
];

pub(super) fn insert_cargo_dependency(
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
    let sorted = keys.is_sorted();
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

pub(super) fn insert_npm_dependency(
    content: &str,
    package: &str,
    version: &str,
) -> Result<String, DxError> {
    let bad = |_| DxError::failure("manifest is not valid JSON");
    let root: Value = serde_json::from_str(content).map_err(bad)?;
    let Some(root_object) = root.as_object() else {
        return Err(DxError::failure("manifest root is not an object"));
    };
    let key = serde_json::to_string(package).map_err(bad)?;
    let value = serde_json::to_string(version).map_err(bad)?;
    let out = npm_splice(content, &key, &value)?;
    let reparsed: Value = serde_json::from_str(&out)
        .map_err(|error| DxError::failure(format!("edit did not round-trip: {error}")))?;
    let mut expected = root_object.clone();
    let deps = expected
        .entry("dependencies")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(deps_object) = deps.as_object_mut() {
        drop(deps_object.insert(package.to_owned(), Value::String(version.to_owned())));
    }
    if reparsed != Value::Object(expected) {
        return Err(DxError::failure("edit did not round-trip"));
    }
    let declared = NPM_SECTIONS
        .iter()
        .filter(|section| {
            reparsed
                .get(**section)
                .and_then(|text| text.get(package))
                .is_some()
        })
        .count();
    if declared != 1 {
        return Err(DxError::failure("edit did not round-trip"));
    }
    Ok(out)
}

fn npm_splice(content: &str, key: &str, value: &str) -> Result<String, DxError> {
    let mut scan = JsonScan {
        at: 0,
        text: content,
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
    if let Some(&(_, at)) = members.iter().find(|member| member.0 == "dependencies") {
        return npm_add_to_section(content, at, unit, key, value, multiline);
    }
    let before_dev = members
        .iter()
        .position(|member| member.0 == "devDependencies")
        .filter(|index| *index > 0);
    let after = before_dev
        .and_then(|index| members.get(index.saturating_sub(1)))
        .map_or(last_root_value, |member| member.1);
    npm_add_section(content, after, unit, key, value, multiline)
}

fn npm_add_to_section(
    content: &str,
    at: usize,
    unit: &str,
    key: &str,
    value: &str,
    multiline: bool,
) -> Result<String, DxError> {
    if !part(content, at..)?.starts_with('{') {
        return Err(DxError::failure("dependency section is not an object"));
    }
    let eol = eol(content);
    let mut scan = JsonScan { at, text: content };
    let entries = scan
        .members()
        .map_err(|error| DxError::failure(format!("manifest is not valid JSON: {error}")))?;
    let close = scan.at;
    let Some(&(_, last)) = entries.last() else {
        return npm_fill_empty_section(content, at, close, unit, key, value, multiline);
    };
    scan.at = last;
    scan.skip_value()
        .map_err(|error| DxError::failure(format!("manifest is not valid JSON: {error}")))?;
    let end = scan.at;
    let entry = if part(content, at..close)?.contains('\n') {
        format!(",{eol}{}{key}: {value}", line_indent(content, last)?)
    } else {
        format!(", {key}: {value}")
    };
    splice(content, end, &entry)
}

fn npm_fill_empty_section(
    content: &str,
    at: usize,
    close: usize,
    unit: &str,
    key: &str,
    value: &str,
    multiline: bool,
) -> Result<String, DxError> {
    let eol = eol(content);
    let parent = line_indent(content, at)?;
    let entry = if multiline {
        format!("{{{eol}{parent}{unit}{key}: {value}{eol}{parent}}}")
    } else {
        format!("{{ {key}: {value} }}")
    };
    Ok(format!(
        "{}{entry}{}",
        part(content, ..at)?,
        part(content, close.saturating_add(1)..)?
    ))
}

fn npm_add_section(
    content: &str,
    after: usize,
    unit: &str,
    key: &str,
    value: &str,
    multiline: bool,
) -> Result<String, DxError> {
    let eol = eol(content);
    let section = if multiline {
        format!("\"dependencies\": {{{eol}{unit}{unit}{key}: {value}{eol}{unit}}}")
    } else {
        format!("\"dependencies\": {{ {key}: {value} }}")
    };
    let mut scan = JsonScan {
        at: after,
        text: content,
    };
    scan.skip_value()
        .map_err(|error| DxError::failure(format!("manifest is not valid JSON: {error}")))?;
    let end = scan.at;
    let entry = if multiline {
        format!(",{eol}{unit}{section}")
    } else {
        format!(", {section}")
    };
    splice(content, end, &entry)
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

pub(super) fn insert_paket_dependency(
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
        let tokens = paket::words(line);
        let Some(first) = tokens.first() else {
            continue;
        };
        let kind = &first.2;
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
    let eol = eol(content);
    let indent = leading_whitespace(line)?;
    let end = start.saturating_add(line.len());
    let mut entry = String::new();
    if !line.ends_with('\n') {
        entry.push_str(eol);
    }
    let shown_indent = if anchor.is_some() { indent } else { "" };
    if anchor.is_none() {
        entry.push_str(eol);
    }
    write!(entry, "{shown_indent}nuget {package} {version}{eol}").unwrap_or_default();
    splice(content, end, &entry)
}

pub(super) fn insert_pyproject_dependency(
    content: &str,
    package: &str,
    version: &str,
) -> Result<String, DxError> {
    let mut doc = content
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| DxError::failure(format!("manifest is not valid TOML: {error}")))?;
    let project = doc
        .get_mut("project")
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| DxError::failure("no [project] table"))?;
    let item = project
        .entry("dependencies")
        .or_insert_with(|| toml_edit::value(Array::new()));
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
        .and_then(|parsed| {
            parsed
                .get("project")
                .and_then(|section| section.get("dependencies"))
                .and_then(|deps| deps.as_array())
                .map(|items| {
                    items
                        .iter()
                        .any(|value| value.as_str() == Some(requirement.as_str()))
                })
        })
        .unwrap_or(false);
    if !kept {
        return Err(DxError::failure("edit did not round-trip"));
    }
    Ok(out)
}

fn after_top_level_gem(content: &str) -> Option<usize> {
    let mut offset = 0usize;
    let mut found = None;
    let mut open = None;
    for line in content.split_inclusive('\n') {
        offset = offset.saturating_add(line.len());
        let code = line.trim();
        if code.is_empty() || code.starts_with('#') {
            continue;
        }
        let word = code
            .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
            .next()
            .unwrap_or_default();
        let rest = code.strip_prefix(word).unwrap_or_default();
        let nests = [";", "|", "<<"].iter().any(|mark| code.contains(mark))
            || has_word(rest, &GEMFILE_BLOCKS);
        if line.starts_with([' ', '\t', '"', '\'', '[', ']', '(', ')', '{', '}', ':']) {
            if nests || has_word(code, &GEMFILE_CONDITIONS) {
                return found;
            }
            open = open.and(Some(offset));
            continue;
        }
        let plain = GEMFILE_CALLS.contains(&word);
        let known = plain || GEMFILE_OPENERS.contains(&word);
        if !known || rest.starts_with(':') || rest.trim_start().starts_with('=') {
            return found;
        }
        found = open.take().or(found);
        if !plain || nests || (word != "gem" && rest.contains('{')) {
            return found;
        }
        open = (word == "gem").then_some(offset);
    }
    open.or(found)
}

fn has_word(code: &str, words: &[&str]) -> bool {
    code.split(|ch: char| !ch.is_alphanumeric() && ch != '_')
        .any(|word| words.contains(&word))
}

pub(super) fn insert_gem(content: &str, package: &str, version: &str) -> Result<String, DxError> {
    let mut parts = version.split('.');
    let requirement = match (parts.next(), parts.next()) {
        (Some(major), Some(minor)) => format!("{major}.{minor}"),
        (Some(major), None) => major.to_owned(),
        _ => return Err(DxError::failure("empty gem version")),
    };
    let eol = eol(content);
    let code: usize = content
        .split_inclusive('\n')
        .take_while(|line| line.trim_end_matches(['\r', '\n']) != "__END__")
        .map(str::len)
        .sum();
    let at = after_top_level_gem(part(content, ..code)?).unwrap_or(code);
    let mut entry = String::new();
    if at == content.len() && !content.is_empty() && !content.ends_with('\n') {
        entry.push_str(eol);
    }
    write!(entry, "gem \"{package}\", \"~> {requirement}\"{eol}").unwrap_or_default();
    splice(content, at, &entry)
}
