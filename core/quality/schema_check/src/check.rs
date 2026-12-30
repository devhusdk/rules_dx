use jsonschema::error::ValidationErrorKind;
use jsonschema::{ValidationError, Validator, draft4, draft6, draft7, draft201909, draft202012};
use serde_json::Value;

use crate::known::Known;
use crate::node::{
    At, Declared, Document, Flat, MISMATCH, MISSING, Problem, REMOTE, SYNTAX, UNREAD, child,
};
use crate::schemas::{Schemas, located};
use crate::{json, known, lookalike, toml, yaml};

const DRAFT_HOST: &str = "json-schema.org/";

type DraftCheck = for<'value> fn(&'value Value) -> Result<(), ValidationError<'value>>;

const DRAFTS: &[(&str, DraftCheck)] = &[
    ("draft-04/schema", draft4::meta::validate),
    ("draft-06/schema", draft6::meta::validate),
    ("draft-07/schema", draft7::meta::validate),
    ("draft/2019-09/schema", draft201909::meta::validate),
    ("draft/2020-12/schema", draft202012::meta::validate),
];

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
    let known = known::of(path);
    if known.is_none() && !lookalike::may_name_a_schema(text) {
        return Vec::new();
    }
    let read = match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("toml") => toml::read(text),
        Some("json" | "jsonc") => json::read(text),
        Some("yaml" | "yml") => yaml::read(text),
        _ if text.trim_start().starts_with('{') => json::read(text),
        _ => yaml::read(text),
    };
    let documents = match read {
        Ok(documents) => documents,
        Err(problem) => return vec![problem],
    };
    let mut problems: Vec<Problem> = documents
        .iter()
        .flat_map(|document| {
            check_document(path, document, schemas, known).unwrap_or_else(|problem| vec![problem])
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
    known: Option<&Known>,
) -> Result<Vec<Problem>, Problem> {
    let Some(declared) = document.declared.as_ref() else {
        return known.map_or_else(
            || Ok(Vec::new()),
            |known| mismatches(&known.validator()?, document),
        );
    };
    if let Some(validate) = draft_check(&declared.path) {
        let flat = Flat::new(&document.root)?;
        return Ok(validate(&flat.value)
            .err()
            .map(|err| reported(&err, &flat))
            .unwrap_or_default());
    }
    let named = beside(path, declared)?;
    let validator = schemas.validator(&named, path).map_err(|refused| {
        if refused.kind == MISSING && !schemas.has(&named) && in_vendor(&named) {
            remote(path, declared, IN_VENDOR)
        } else {
            Problem::new(declared.at, refused.kind, refused.message)
        }
    })?;
    mismatches(&validator, document)
}

fn mismatches(validator: &Validator, document: &Document) -> Result<Vec<Problem>, Problem> {
    let flat = Flat::new(&document.root)?;
    Ok(validator
        .iter_errors(&flat.value)
        .flat_map(|err| reported(&err, &flat))
        .collect())
}

fn on_draft_host(path: &str) -> Option<&str> {
    path.strip_prefix("https://")
        .or_else(|| path.strip_prefix("http://"))?
        .strip_prefix(DRAFT_HOST)
}

fn draft_check(path: &str) -> Option<DraftCheck> {
    let rest = on_draft_host(path)?;
    let name = rest.strip_suffix('#').unwrap_or(rest);
    DRAFTS
        .iter()
        .find(|draft| draft.0 == name)
        .map(|draft| draft.1)
}

fn copy_name(path: &str) -> String {
    let address = path.split_once("://").map_or(path, |(_, rest)| rest);
    let whole = address.split(['?', '#']).next().unwrap_or(address);
    let last = whole.trim_end_matches('/').rsplit('/').next();
    let name = last.unwrap_or_default();
    let name = name.strip_suffix(".json").unwrap_or(name);
    let stem: String = name
        .strip_suffix(".schema")
        .unwrap_or(name)
        .trim_start_matches('.')
        .chars()
        .map(|letter| match letter {
            '-' | '.' | '_' => letter,
            _ if letter.is_ascii_alphanumeric() => letter,
            _ => '-',
        })
        .collect();
    let stem = if stem.is_empty() { "schema" } else { &stem };
    format!("{stem}.schema.json")
}

const NOT_HERE: &str = "is not a file of this repository, and dx downloads no schema";
const IN_PACKAGE: &str = "is in an npm package, and dx reads no schema from node_modules";
const IN_VENDOR: &str = "is in a vendor directory and is not an input";

fn in_vendor(path: &str) -> bool {
    path.split('/').any(|part| part == "vendor")
}

fn remote(file: &str, declared: &Declared, why: &str) -> Problem {
    let path = declared.path.as_str();
    let name = copy_name(path);
    let copy = file.rsplit_once('/').map_or_else(
        || name.clone(),
        |(directory, _)| format!("{directory}/{name}"),
    );
    let line = (declared.line)(&format!("./{name}"));
    let mut message = format!(
        "not validated: {path} {why}; save a copy as `{copy}`, name it with `{line}` and add it to the schemas of the target that owns {file}, or put the tag no-typecheck on that target"
    );
    if on_draft_host(path).is_some() {
        let known: Vec<String> = DRAFTS
            .iter()
            .map(|draft| format!("https://{DRAFT_HOST}{}", draft.0))
            .collect();
        message.push_str("; the schema drafts that need no copy are ");
        message.push_str(&known.join(", "));
    }
    Problem::new(declared.at, REMOTE, message)
}

fn beside(file: &str, declared: &Declared) -> Result<String, Problem> {
    let path = declared.path.as_str();
    if path.contains("://") || path.starts_with('/') {
        return Err(remote(file, declared, NOT_HERE));
    }
    if path.split('/').any(|part| part == "node_modules") {
        return Err(remote(file, declared, IN_PACKAGE));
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
                let _parent = parts
                    .pop()
                    .ok_or_else(|| remote(file, declared, NOT_HERE))?;
            }
            name => parts.push(name),
        }
    }
    Ok(parts.join("/"))
}

fn reported(err: &ValidationError<'_>, flat: &Flat) -> Vec<Problem> {
    let deeper = branch_causes(err);
    if !deeper.is_empty() {
        return deeper
            .into_iter()
            .flat_map(|cause| reported(cause, flat))
            .collect();
    }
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

fn branch_causes<'error>(
    err: &'error ValidationError<'_>,
) -> Vec<&'error ValidationError<'static>> {
    let (ValidationErrorKind::AnyOf { context } | ValidationErrorKind::OneOfNotValid { context }) =
        err.kind()
    else {
        return Vec::new();
    };
    let depth = |cause: &ValidationError<'_>| cause.instance_path().as_str().split('/').count();
    let deepest = context
        .iter()
        .flatten()
        .map(depth)
        .max()
        .unwrap_or_default();
    if deepest <= depth(err) {
        return Vec::new();
    }
    context
        .iter()
        .flatten()
        .filter(|cause| depth(cause) == deepest)
        .collect()
}
