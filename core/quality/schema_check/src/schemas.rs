use core::error::Error;
use std::collections::BTreeMap;
use std::sync::Arc;

use jsonschema::error::ValidationErrorKind;
use jsonschema::{Draft, ReferencingError, Retrieve, Uri, ValidationError, Validator};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use semver::{Version, VersionReq};
use serde_json::Value;

use crate::node::{INVALID, MISSING, REMOTE};

const ROOT: &str = "file:///";

// Why: Draft 2019-09 checks every keyword of Draft 7, the default of the YAML and TOML editors, and also the keywords beside a `$ref`, `unevaluated*` and `dependentRequired`.
const DEFAULT_DRAFT: Draft = Draft::Draft201909;

const PATH: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'/')
    .remove(b'_')
    .remove(b'~');

fn url(path: &str) -> String {
    format!("{ROOT}{}", utf8_percent_encode(path, PATH))
}

#[derive(Clone, Debug)]
struct Listed(Arc<BTreeMap<String, Value>>);

impl Retrieve for Listed {
    fn retrieve(&self, uri: &Uri<String>) -> Result<Value, Box<dyn Error + Send + Sync>> {
        let name = uri.as_str();
        self.0
            .get(name.split('#').next().unwrap_or(name))
            .cloned()
            .ok_or_else(|| "not listed".into())
    }
}

pub(crate) struct Refused {
    pub kind: &'static str,
    pub message: String,
}

#[derive(Debug)]
pub struct Schemas {
    broken: BTreeMap<String, String>,
    listed: Listed,
}

impl Schemas {
    #[must_use]
    pub fn new(files: &BTreeMap<String, Vec<u8>>) -> Self {
        let mut broken = BTreeMap::new();
        let mut listed = BTreeMap::new();
        for (path, bytes) in files {
            match serde_json::from_slice::<Value>(bytes) {
                Ok(schema) => {
                    let id = schema
                        .get("$id")
                        .or_else(|| schema.get("id"))
                        .and_then(Value::as_str);
                    if let Some(id) = id {
                        let _new = listed
                            .entry(id.trim_end_matches('#').to_owned())
                            .or_insert_with(|| schema.clone());
                    }
                    let _old = listed.insert(url(path), schema);
                }
                Err(err) => {
                    let _new = broken.insert(path.clone(), err.to_string());
                }
            }
        }
        Self {
            broken,
            listed: Listed(Arc::new(listed)),
        }
    }

    pub(crate) fn has(&self, path: &str) -> bool {
        self.broken.contains_key(path) || self.listed.0.contains_key(&url(path))
    }

    pub(crate) fn validator(&self, path: &str, owner: &str) -> Result<Validator, Refused> {
        let invalid = |detail: &str| Refused {
            kind: INVALID,
            message: format!("not validated: the schema {path} is not usable: {detail}"),
        };
        if let Some(detail) = self.broken.get(path) {
            return Err(invalid(detail));
        }
        let base = url(path);
        let Some(schema) = self.listed.0.get(&base) else {
            return Err(Refused {
                kind: MISSING,
                message: format!(
                    "not validated: the schema {path} is not an input; check that the file exists and add it to the schemas of the target that owns {owner}"
                ),
            });
        };
        let mut options = jsonschema::options()
            .should_validate_formats(true)
            .with_format("semver", |text: &str| Version::parse(text).is_ok())
            .with_format("semver-requirement", |text: &str| {
                VersionReq::parse(text).is_ok()
            })
            .with_base_uri(base)
            .with_retriever(self.listed.clone());
        if schema.get("$schema").is_none() {
            options = options.with_draft(DEFAULT_DRAFT);
        }
        options.build(schema).map_err(|err| {
            self.unusable(&err, path, owner)
                .unwrap_or_else(|| invalid(&located(&err)))
        })
    }

    fn unusable(&self, err: &ValidationError<'_>, path: &str, owner: &str) -> Option<Refused> {
        let ValidationErrorKind::Referencing(ReferencingError::Unretrievable { ref uri, .. }) =
            *err.kind()
        else {
            return None;
        };
        let target = uri.split('#').next().unwrap_or(uri);
        let Some(encoded) = target.strip_prefix(ROOT) else {
            return Some(Refused {
                kind: REMOTE,
                message: format!(
                    "not validated: the schema {path} refers to {target}, which is not a file of this repository; check in a copy with that `$id` and add it to the schemas of the target that owns {owner}"
                ),
            });
        };
        let named = percent_decode_str(encoded).decode_utf8_lossy();
        Some(self.broken.get(named.as_ref()).map_or_else(
            || Refused {
                kind: MISSING,
                message: format!(
                    "not validated: the schema {path} refers to {named}, which is not an input; check that the file exists and add it to the schemas of the target that owns {owner}"
                ),
            },
            |detail| Refused {
                kind: INVALID,
                message: format!(
                    "not validated: the schema {path} refers to {named}, which is not usable: {detail}"
                ),
            },
        ))
    }
}

pub(crate) fn located(err: &ValidationError<'_>) -> String {
    let pointer = err.instance_path().as_str();
    if pointer.is_empty() {
        err.masked().to_string()
    } else {
        format!("{pointer}: {}", err.masked())
    }
}
