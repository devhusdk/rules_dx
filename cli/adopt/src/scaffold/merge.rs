use super::FileKind;
use super::editor::{TOML_ASSOCIATIONS_KEY, TOOL_EDITOR_EXTENSIONS};
use super::workflow::{
    CONSUMER_WORKFLOW_OWNER, CONSUMER_WORKFLOW_PIN, CONSUMER_WORKFLOW_REPO, repin_gitlab_line,
};
use dx_merge::jsonc;
use dx_merge::yaml_scalar;
use serde_json::Value;

const NESTED_SETTINGS: [&str; 5] = [
    TOML_ASSOCIATIONS_KEY,
    "files.watcherExclude",
    "search.exclude",
    "ui.diagnostic.analyses",
    "eslint.options",
];

const TOOL_SETTINGS: [&[&str]; 9] = [
    &["ruff.configuration"],
    &["ruff.path"],
    &["eslint.runtime"],
    &["biome.lsp.bin"],
    &["shellcheck.executablePath"],
    &["eslint.options", "overrideConfigFile"],
    &["biome.configurationPath"],
    &["stylelint.configFile"],
    &["ui.diagnostic.staticcheck"],
];

pub(super) fn merge_owned(
    kind: FileKind,
    existing: &str,
    generated: &str,
) -> Result<String, dx_merge::Error> {
    match kind {
        FileKind::Generated => Ok(generated.to_owned()),
        FileKind::WriteOnce | FileKind::Bazelignore => Ok(existing.to_owned()),
        FileKind::VscodeKeys => merge_vscode_keys(existing, generated),
        FileKind::VscodeRecommendations => merge_vscode_recommendations(existing, generated),
        FileKind::DevcontainerPins => {
            let wanted = jsonc::parse(generated)?;
            let current = jsonc::parse(existing)?;
            let mut text = existing.to_owned();
            let image = wanted
                .get("image")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if current
                .get("image")
                .and_then(|value| value.as_str())
                .is_some_and(|old| old != image && image_repository(old) == image_repository(image))
            {
                text = jsonc::set_keys(&text, &[(&["image"], image.into())])?;
            }
            for (feature, _) in wanted
                .get("features")
                .and_then(|value| value.as_object())
                .into_iter()
                .flatten()
            {
                let base = feature_base(feature);
                text = jsonc::rename_key(
                    &text,
                    &["features"],
                    |name| feature_base(name) == base,
                    feature,
                )?;
            }
            Ok(text)
        }
        FileKind::GitlabPin => Ok(existing
            .split_inclusive('\n')
            .map(|line| repin_gitlab_line(line, CONSUMER_WORKFLOW_PIN))
            .collect()),
        FileKind::CiPin(workflow) => {
            let action = format!("{CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{workflow}");
            Ok(yaml_scalar::set_uses_ref(
                existing,
                &action,
                CONSUMER_WORKFLOW_PIN,
            ))
        }
    }
}

fn merge_vscode_keys(existing: &str, generated: &str) -> Result<String, dx_merge::Error> {
    let value = jsonc::parse(generated)?;
    let mut pending: Vec<(Vec<&str>, Value)> = Vec::new();
    for (key, setting) in value.as_object().into_iter().flatten() {
        match setting.as_object() {
            Some(nested) if NESTED_SETTINGS.contains(&key.as_str()) => {
                for (inner, leaf) in nested {
                    pending.push((vec![key.as_str(), inner.as_str()], leaf.clone()));
                }
            }
            _ => pending.push((vec![key.as_str()], setting.clone())),
        }
    }
    let edits: Vec<(&[&str], Value)> = pending
        .iter()
        .map(|entry| (entry.0.as_slice(), entry.1.clone()))
        .collect();
    let text = jsonc::set_keys(existing, &edits)?;
    let stale: Vec<&[&str]> = TOOL_SETTINGS
        .iter()
        .copied()
        .filter(|path| !edits.iter().any(|entry| entry.0 == *path))
        .collect();
    jsonc::remove_keys(&text, &stale)
}

fn merge_vscode_recommendations(
    existing: &str,
    generated: &str,
) -> Result<String, dx_merge::Error> {
    let unwanted = jsonc::parse(existing)?
        .get("unwantedRecommendations")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    let wanted = jsonc::parse(generated)?;
    let mut text = existing.to_owned();
    for id in wanted
        .get("recommendations")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
    {
        let skipped = unwanted.iter().any(|other| {
            other.as_str().map(str::to_lowercase) == id.as_str().map(str::to_lowercase)
        });
        if !skipped {
            text = jsonc::append_missing(&text, &["recommendations"], id)?;
        }
    }
    let stale: Vec<Value> = TOOL_EDITOR_EXTENSIONS
        .iter()
        .map(|&(_, id, _)| Value::from(id))
        .filter(|id| {
            !wanted
                .get("recommendations")
                .and_then(|value| value.as_array())
                .is_some_and(|ids| ids.contains(id))
        })
        .collect();
    jsonc::remove_array_values(&text, &["recommendations"], &stale)
}

fn image_repository(image: &str) -> &str {
    let name = image.split_once('@').map_or(image, |(name, _)| name);
    match name.rsplit_once(':') {
        Some((repository, tag)) if !tag.contains('/') => repository,
        _ => name,
    }
}

fn feature_base(feature: &str) -> &str {
    match feature.rsplit_once(':') {
        Some((base, tag)) if !tag.contains('/') => base,
        _ => feature,
    }
}
