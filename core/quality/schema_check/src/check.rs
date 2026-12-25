use jsonschema::error::ValidationErrorKind;
use jsonschema::{Draft, ValidationError};

use crate::node::{At, Declared, Document, Flat, MISMATCH, Problem, REMOTE, SYNTAX, UNREAD, child};
use crate::schemas::{Schemas, located};
use crate::{json, toml, yaml};

const MARKS: &[&str] = &["$schema", "#:schema"];

const DRAFTS: &[&str] = &["http://json-schema.org/", "https://json-schema.org/"];

#[must_use]
pub fn check_file(path: &str, bytes: &[u8], schemas: &Schemas) -> Vec<Problem> {
    let Ok(text) = core::str::from_utf8(bytes) else {
        return vec![Problem::new(
            At::START,
            SYNTAX,
            "not validated: the file is not UTF-8",
        )];
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if !MARKS.iter().any(|mark| text.contains(mark)) {
        return Vec::new();
    }
    let read = match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("toml") => toml::read(text),
        Some("yaml" | "yml") => yaml::read(text),
        _ => json::read(text),
    };
    let documents = match read {
        Ok(documents) => documents,
        Err(problem) => return vec![problem],
    };
    let mut problems: Vec<Problem> = documents
        .iter()
        .flat_map(|document| {
            check_document(path, document, schemas).unwrap_or_else(|problem| vec![problem])
        })
        .collect();
    problems.sort();
    problems.dedup();
    problems
}

fn check_document(
    path: &str,
    document: &Document,
    schemas: &Schemas,
) -> Result<Vec<Problem>, Problem> {
    let Some(declared) = document.declared.as_ref() else {
        return Ok(Vec::new());
    };
    if DRAFTS.iter().any(|host| declared.path.starts_with(host)) {
        let flat = Flat::new(&document.root)?;
        return Ok(if Draft::default().detect(&flat.value) == Draft::Unknown {
            Vec::new()
        } else {
            jsonschema::meta::validate(&flat.value)
                .err()
                .map(|err| reported(&err, &flat))
                .unwrap_or_default()
        });
    }
    let named = beside(path, declared)?;
    let validator = schemas
        .validator(&named, path)
        .map_err(|refused| Problem::new(declared.at, refused.kind, refused.message))?;
    let flat = Flat::new(&document.root)?;
    Ok(validator
        .iter_errors(&flat.value)
        .flat_map(|err| reported(&err, &flat))
        .collect())
}

fn beside(file: &str, declared: &Declared) -> Result<String, Problem> {
    let path = declared.path.as_str();
    let remote = || {
        Problem::new(
            declared.at,
            REMOTE,
            format!(
                "not validated: the schema {path} is not a file of this repository; check in a copy and name it by its relative path"
            ),
        )
    };
    if path.contains("://") || path.starts_with('/') {
        return Err(remote());
    }
    if path.is_empty() || path.contains('#') {
        return Err(Problem::new(
            declared.at,
            UNREAD,
            format!("not validated: `{path}` is not the path of a schema file"),
        ));
    }
    let mut parts: Vec<&str> = file.split('/').collect();
    let _file_name = parts.pop();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = parts.pop().ok_or_else(remote)?;
            }
            name => parts.push(name),
        }
    }
    Ok(parts.join("/"))
}

fn reported(err: &ValidationError<'_>, flat: &Flat) -> Vec<Problem> {
    let pointer = err.instance_path().as_str();
    match *err.kind() {
        ValidationErrorKind::AdditionalProperties { ref unexpected }
        | ValidationErrorKind::UnevaluatedProperties { ref unexpected } => unexpected
            .iter()
            .map(|key| {
                let path = child(pointer, key);
                Problem::new(
                    flat.at(&path),
                    MISMATCH,
                    format!("{path}: the schema does not allow this key"),
                )
            })
            .collect(),
        _ => vec![Problem::new(flat.at(pointer), MISMATCH, located(err))],
    }
}
