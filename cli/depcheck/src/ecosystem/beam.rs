use alloc::collections::BTreeMap;
use dx_manifest::Format as _;
use dx_mix_exs::MixExs;
use regex::Regex;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{normalize_lower, put};

pub const REBAR_CONFIG: &str = "rebar.config";

fn dep_info(raw: &str, spec: &str, category: &str, optional: bool) -> DepInfo {
    DepInfo {
        category: category.to_owned(),
        optional,
        package: String::new(),
        peer: false,
        platform: false,
        raw: raw.to_owned(),
        sha256: String::new(),
        spec: if spec.trim().is_empty() || spec.contains(" or ") {
            "*".to_owned()
        } else {
            spec.trim().to_owned()
        },
    }
}

#[inline]
pub fn parse_elixir_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let mut deps = BTreeMap::new();
    for package in MixExs
        .read(text)
        .map_err(DepcheckError::Manifest)?
        .dependencies
    {
        let category = match package.group.as_str() {
            "" | "prod" => "prod",
            _ => "dev",
        };
        let optional = package
            .options
            .iter()
            .filter_map(|option| option.strip_prefix("optional:"))
            .any(|value| value.trim() == "true");
        put(
            &mut deps,
            normalize_lower(&package.name),
            dep_info(&package.name, &package.requirement, category, optional),
        );
    }
    Ok(deps)
}

#[inline]
pub fn parse_hex_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    super::locked_versions(path, normalize_lower)
}

fn bracket_list(text: &str, from: usize) -> Option<&str> {
    let open = from.saturating_add(text.get(from..)?.find('[')?);
    let list = text.get(open..)?;
    let mut depth = 0usize;
    let mut in_string = false;
    for (at, ch) in list.char_indices() {
        match ch {
            '"' => in_string = !in_string,
            '[' | '{' if !in_string => depth = depth.saturating_add(1),
            ']' | '}' if !in_string => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return list.get(1..at);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_elements(body: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut start = 0usize;
    for (at, ch) in body.char_indices() {
        match ch {
            '"' => in_string = !in_string,
            '[' | '{' if !in_string => depth = depth.saturating_add(1),
            ']' | '}' if !in_string => depth = depth.saturating_sub(1),
            ',' if !in_string && depth == 0 => {
                out.push(body.get(start..at).unwrap_or_default());
                start = at.saturating_add(1);
            }
            _ => {}
        }
    }
    out.push(body.get(start..).unwrap_or_default());
    out.into_iter()
        .map(str::trim)
        .filter(|element| !element.is_empty())
        .collect()
}

#[inline]
pub fn parse_erlang_manifest(raw: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text: String = raw
        .lines()
        .map(|line| line.split('%').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let head = Regex::new(r"\{\s*deps\s*,").map_err(DepcheckError::ManifestRegex)?;
    let name_re = Regex::new(r#"^\{?\s*([a-z][A-Za-z0-9_]*)\s*(?:,\s*"([^"]*)")?"#)
        .map_err(DepcheckError::ManifestRegex)?;
    let mut deps = BTreeMap::new();
    for found in head.find_iter(&text) {
        let Some(body) = bracket_list(&text, found.end()) else {
            continue;
        };
        for element in split_elements(body) {
            let Some(caps) = name_re.captures(element) else {
                continue;
            };
            let _previous = deps.entry(normalize_lower(&caps[1])).or_insert_with(|| {
                dep_info(
                    &caps[1],
                    caps.get(2).map_or("", |group| group.as_str()),
                    "prod",
                    false,
                )
            });
        }
    }
    Ok(deps)
}
