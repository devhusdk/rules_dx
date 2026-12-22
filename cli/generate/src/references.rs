use alloc::collections::BTreeSet;
use std::path::Path;

use dx_merge::jsonc;
use dx_path::state;

use crate::GenerateError;
use crate::tools_gen::ToolConfig;

pub(crate) struct Reference {
    pub export: Option<String>,
    pub label: String,
}

pub(crate) fn targets(config: &ToolConfig, text: &str) -> Vec<String> {
    config
        .references
        .iter()
        .filter_map(|spec| spec.split_once(':'))
        .flat_map(|(syntax, key)| values(syntax, key, text))
        .filter_map(|value| normalize(&value))
        .collect()
}

#[must_use]
#[inline]
pub fn dx_paths(text: &str) -> Vec<String> {
    let is_path = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '/' | '-');
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.find(".dx/").and_then(|at| rest.split_at_checked(at)) {
        let start = before
            .char_indices()
            .rfind(|entry| {
                let ch = &entry.1;
                !is_path(*ch)
            })
            .map_or(0, |(i, ch)| i + ch.len_utf8());
        let end = after
            .find(|ch: char| !is_path(ch))
            .map_or(rest.len(), |i| before.len() + i);
        let Some(token) = rest.get(start..end) else {
            break;
        };
        let relative = token.strip_prefix("./").unwrap_or(token);
        let bare = relative.trim_end_matches(['/', '.']);
        if bare.starts_with(".dx/") && !out.iter().any(|path| path == bare) {
            out.push(bare.to_owned());
        }
        rest = rest.get(end..).unwrap_or_default();
    }
    out
}

pub(crate) fn resolve(
    config: &ToolConfig,
    file: &str,
    text: &str,
    files: &BTreeSet<String>,
) -> Result<Vec<Reference>, GenerateError> {
    let mut found: BTreeSet<String> = BTreeSet::new();
    for spec in config.references {
        let Some((syntax, key)) = spec.split_once(':') else {
            continue;
        };
        for value in values(syntax, key, text) {
            let problem = |problem: &str| GenerateError::Reference {
                tool: config.id.to_owned(),
                file: file.to_owned(),
                path: value.clone(),
                problem: problem.to_owned(),
            };
            let path = normalize(&value).ok_or_else(|| problem("it points outside the repo"))?;
            if Path::new(&path).starts_with(state::LOCAL_DIR) {
                return Err(problem(
                    "it is local state that a fresh clone does not have; run `dx config override`",
                ));
            }
            let prefix = format!("{path}/");
            let matched: Vec<&String> = files
                .iter()
                .filter(|candidate| **candidate == path || candidate.starts_with(&prefix))
                .filter(|candidate| !is_build(candidate))
                .collect();
            if matched.is_empty() {
                return Err(problem("no such file or directory in the workspace"));
            }
            found.extend(matched.into_iter().cloned());
        }
    }
    Ok(found
        .into_iter()
        .map(|path| match package(&path, files) {
            Some(package) => Reference {
                label: format!(
                    "//{package}:{}",
                    path.get(package.len() + 1..).unwrap_or_default()
                ),
                export: None,
            },
            None => Reference {
                label: format!("//:{path}"),
                export: Some(path),
            },
        })
        .collect())
}

fn is_build(path: &str) -> bool {
    matches!(path.rsplit('/').next(), Some("BUILD" | "BUILD.bazel"))
}

fn package<'input>(path: &'input str, files: &BTreeSet<String>) -> Option<&'input str> {
    let mut dir = path;
    while let Some((parent, _)) = dir.rsplit_once('/') {
        if files.contains(&format!("{parent}/BUILD.bazel"))
            || files.contains(&format!("{parent}/BUILD"))
        {
            return Some(parent);
        }
        dir = parent;
    }
    None
}

fn normalize(value: &str) -> Option<String> {
    let value = value.replace('\\', "/");
    if value.starts_with('/') || value.contains(':') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in value.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                let _unused1 = parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn values(syntax: &str, key: &str, text: &str) -> Vec<String> {
    if syntax == "json" {
        return json_paths(key, text);
    }
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with(['#', ';']) {
            continue;
        }
        if syntax == "toml" && line.starts_with('[') {
            break;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if !name.trim().eq_ignore_ascii_case(key) {
            continue;
        }
        let value = value.trim();
        match syntax {
            "ini" => out.extend(
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned),
            ),
            "toml" => {
                let quote = value.chars().next().filter(|ch| matches!(ch, '"' | '\''));
                if let Some((inner, _)) = quote.and_then(|quote| value.get(1..)?.split_once(quote))
                {
                    out.push(inner.to_owned());
                }
            }
            _ => {}
        }
    }
    out
}

fn json_paths(key: &str, text: &str) -> Vec<String> {
    let Ok(root) = jsonc::parse(text) else {
        return Vec::new();
    };
    let Some(value) = root.get(key) else {
        return Vec::new();
    };
    value
        .as_array()
        .into_iter()
        .flatten()
        .chain([value])
        .filter_map(|item| item.as_str())
        .filter(|item| is_json_path(item))
        .map(str::to_owned)
        .collect()
}

fn is_json_path(value: &str) -> bool {
    value.starts_with('.')
        || Path::new(value)
            .extension()
            .is_some_and(|extension| extension == "json" || extension == "jsonc")
}

#[cfg(test)]
mod tests {
    #[test]
    fn dx_paths_finds_each_dx_token_once() {
        let text = "export { default } from \"./.dx/config/eslint/extra.mjs\";\n\
                    extend = '.dx/config/ruff/base.toml' # .dx/config/ruff/base.toml\n\
                    other.dx/x ../.dx/up \u{e9}.dx/bazelrc";
        assert_eq!(
            super::dx_paths(text),
            [
                ".dx/config/eslint/extra.mjs",
                ".dx/config/ruff/base.toml",
                ".dx/bazelrc"
            ]
        );
    }
}
