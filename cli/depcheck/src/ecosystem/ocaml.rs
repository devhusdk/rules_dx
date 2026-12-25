use alloc::collections::BTreeMap;
use dx_lockfiles::opam::{self, Dependency};
use regex::Regex;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::put;

const TOOLS: [&str; 8] = [
    "ocaml",
    "dune",
    "odoc",
    "ocamlformat",
    "ocamlfind",
    "ocaml-lsp-server",
    "merlin",
    "utop",
];

#[inline]
pub fn parse_ocaml_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let mut deps = BTreeMap::new();
    for (key, optional) in [("depends", false), ("depopts", true)] {
        for Dependency { name, filter, .. } in
            opam::dependencies(&text, key).map_err(DepcheckError::ManifestFile)?
        {
            if TOOLS.contains(&name.as_str()) {
                continue;
            }
            let category = if has_flag(&filter, &["with-test", "with-dev-setup", "with-doc"]) {
                "dev"
            } else if has_flag(&filter, &["build"]) {
                "build"
            } else {
                "prod"
            };
            put(
                &mut deps,
                name.clone(),
                DepInfo {
                    category: category.to_owned(),
                    optional,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name,
                    sha256: String::new(),
                    spec: opam_spec(&filter),
                },
            );
        }
    }
    Ok(deps)
}

#[inline]
pub fn parse_ocaml_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    Ok(opam::pins(&text)
        .map_err(DepcheckError::LockFile)?
        .into_iter()
        .map(|(name, pin)| (name, pin.version))
        .collect())
}

fn has_flag(filter: &str, flags: &[&str]) -> bool {
    filter
        .split(|ch: char| !(ch.is_alphanumeric() || ch == '-'))
        .any(|word| flags.contains(&word))
}

fn opam_spec(filter: &str) -> String {
    let Ok(re) = Regex::new(r#"(>=|<=|!=|<|>|=)\s*"([^"]+)""#) else {
        return "*".to_owned();
    };
    let parts: Vec<String> = re
        .captures_iter(filter)
        .map(|caps| match &caps[1] {
            "=" => format!("== {}", &caps[2]),
            op => format!("{op} {}", &caps[2]),
        })
        .collect();
    if parts.is_empty() {
        "*".to_owned()
    } else {
        parts.join(", ")
    }
}
