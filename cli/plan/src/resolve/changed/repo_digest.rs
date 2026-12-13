use std::fs;
use std::path::Path;

use alloc::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::types::ROOT_LOCK;
use crate::resolve::QueryRunner;
use crate::resolve::extension_scope::{self, Scope};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoDigests {
    digests: BTreeMap<String, String>,
    files: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    origins: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    rules: BTreeMap<String, String>,
}

impl RepoDigests {
    #[inline]
    #[must_use]
    pub fn from_map(digests: BTreeMap<String, String>) -> Self {
        Self {
            digests,
            files: BTreeSet::new(),
            origins: BTreeMap::new(),
            rules: BTreeMap::new(),
        }
    }

    #[inline]
    #[must_use]
    pub fn rules(&self) -> &BTreeMap<String, String> {
        &self.rules
    }

    #[inline]
    #[must_use]
    pub fn origins(&self) -> &BTreeMap<String, String> {
        &self.origins
    }

    #[inline]
    #[must_use]
    pub fn files(&self) -> &BTreeSet<String> {
        &self.files
    }

    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.digests.is_empty()
    }

    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.digests.len()
    }

    #[inline]
    #[must_use]
    pub fn map(&self) -> &BTreeMap<String, String> {
        &self.digests
    }
}

pub fn repo_digests(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<RepoDigests, dx_error::DxError> {
    let mut argv = dx_process::settingless_argv(dx_process::SettinglessVerb::Mod, startup_options);
    argv.extend(["show_repo", "--all_repos", "--output=streamed_jsonproto"].map(str::to_owned));
    let result = runner
        .run_query(&argv, workspace)
        .map_err(|error| dx_error::DxError::infra(format!("bazel mod show_repo: {error}")))?;
    if result.code != Some(0i32) {
        return Err(dx_error::DxError::infra(format!(
            "bazel mod show_repo exited with {}: {}",
            result
                .code
                .map_or_else(|| "a signal".to_owned(), |code| code.to_string()),
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    let text = String::from_utf8(result.stdout).map_err(|error| {
        dx_error::DxError::infra(format!("bazel mod show_repo output is not UTF-8: {error}"))
    })?;
    let specs = lock_specs(workspace)?;
    let mut digests = BTreeMap::new();
    let mut referenced = BTreeSet::new();
    let mut origins = BTreeMap::new();
    let mut rules = BTreeMap::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let repo: Value = serde_json::from_str(line).map_err(|error| {
            dx_error::DxError::infra(format!("bazel mod show_repo output: {error}"))
        })?;
        let Some(name) = repo
            .get("canonicalName")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let files: BTreeMap<String, Option<String>> = local_labels(&repo)
            .into_iter()
            .map(|path| {
                let digest = fs::read(workspace.join(&path))
                    .ok()
                    .map(|bytes| dx_digest::Digest::blake3(&bytes).to_hex());
                (path, digest)
            })
            .collect();
        referenced.extend(files.keys().cloned());
        if let Some((origin, path)) = repo
            .get("repoRuleBzlLabel")
            .and_then(Value::as_str)
            .and_then(|label| label.strip_prefix("@@"))
            .and_then(|label| label.split_once("//"))
        {
            let _previous = origins.insert(name.to_owned(), origin.to_owned());
            if let Some((package, file)) = path.split_once(':').filter(|_| origin.is_empty()) {
                let rel = if package.is_empty() {
                    file.to_owned()
                } else {
                    format!("{package}/{file}")
                };
                let _replaced = rules.insert(name.to_owned(), rel);
            }
        }
        let entry = json!({"attrs": repo, "files": files, "lock": specs.get(name)});
        let bytes = serde_json::to_vec(&entry).map_err(|error| {
            dx_error::DxError::infra(format!("cannot digest repo {name}: {error}"))
        })?;
        let _previous = digests.insert(name.to_owned(), dx_digest::Digest::blake3(&bytes).to_hex());
    }
    if digests.is_empty() {
        return Err(dx_error::DxError::infra(
            "bazel mod show_repo listed no repos".to_owned(),
        ));
    }
    Ok(RepoDigests {
        digests,
        files: referenced,
        origins,
        rules,
    })
}

#[inline]
#[must_use]
pub fn changed_repos(base: &RepoDigests, head: &RepoDigests) -> BTreeSet<String> {
    head.digests
        .iter()
        .filter(|entry| base.digests.get(entry.0) != Some(entry.1))
        .map(|entry| entry.0.clone())
        .collect()
}

fn lock_specs(workspace: &Path) -> Result<BTreeMap<String, Value>, dx_error::DxError> {
    let text = match fs::read_to_string(workspace.join(ROOT_LOCK)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BTreeMap::new());
        }
        Err(error) => {
            return Err(dx_error::DxError::from_io(
                format!("cannot read {ROOT_LOCK}: {error}"),
                &error,
            ));
        }
    };
    let lock: Value = serde_json::from_str(&text)
        .map_err(|error| dx_error::DxError::infra(format!("cannot read {ROOT_LOCK}: {error}")))?;
    let mut specs = BTreeMap::new();
    let extensions = lock
        .get("moduleExtensions")
        .and_then(Value::as_object)
        .into_iter()
        .flatten();
    for (key, evaluations) in extensions {
        let Some(Scope::Extension { base, name }) = extension_scope::from_lock_key(key) else {
            continue;
        };
        for evaluation in evaluations
            .as_object()
            .into_iter()
            .flat_map(|map| map.values())
        {
            let generated = evaluation
                .get("generatedRepoSpecs")
                .and_then(Value::as_object)
                .into_iter()
                .flatten();
            for (repo, spec) in generated {
                let _previous = specs.insert(format!("{base}+{name}+{repo}"), spec.clone());
            }
        }
    }
    Ok(specs)
}

fn local_labels(repo: &Value) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    let attributes = repo
        .get("attribute")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for attribute in attributes.filter(|attribute| {
        attribute
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind.starts_with("LABEL"))
    }) {
        let single = attribute.get("stringValue").into_iter();
        let list = attribute
            .get("stringListValue")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        for label in single.chain(list).filter_map(Value::as_str) {
            let rest = label
                .strip_prefix("@@//")
                .or_else(|| label.strip_prefix("@//"))
                .or_else(|| label.strip_prefix("//"));
            let Some((package, name)) = rest.and_then(|rest| rest.split_once(':')) else {
                continue;
            };
            let _inserted = paths.insert(if package.is_empty() {
                name.to_owned()
            } else {
                format!("{package}/{name}")
            });
        }
    }
    paths
}
