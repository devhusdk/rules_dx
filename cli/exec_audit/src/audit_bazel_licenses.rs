use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dx_audit::license_detect::{Detected, LicenseDetector, LicenseFile};
use dx_audit::locks::{BazelInput, BazelSource};
use dx_error::DxError;
use dx_plan::plan;
use dx_plan::resolve::{
    QueryResult, QueryRunner, RepositoryOptionsQuery, quote_set, run_with_query_file,
};
use serde_json::Value;

const LICENSE_RULES: &str = "^_?license rule$";
const LICENSE_PREFIXES: [&str; 4] = ["LICENSE", "LICENCE", "COPYING", "UNLICENSE"];
const FALLBACK_PREFIXES: [&str; 1] = ["COPYRIGHT"];
const MAX_LICENSE_BYTES: u64 = 512 * 1024;
const POLICY_FILE: &str = "license.toml";
const DX_COMMAND_KIND: &str = "^_dx_subcommand rule$";
const PARTIAL_QUERY: i32 = 3;
const READMES: [&str; 2] = ["README.md", "README"];
const UNSUFFIXED_MODULES: [&str; 1] = ["platforms"];

pub(crate) type ModuleKey = (String, String);

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ModuleLicense {
    pub has_text: bool,
    pub license: Option<String>,
    pub candidates: BTreeSet<String>,
}

#[derive(Default)]
struct ModuleTexts {
    files: Vec<LicenseFile>,
    readme: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct ModuleLicenses {
    pub found: BTreeMap<ModuleKey, ModuleLicense>,
    pub unread: Vec<String>,
}

pub(crate) struct ModuleSources<'input> {
    pub bazel_options: &'input [String],
    pub offline: bool,
    pub queries: &'input dyn QueryRunner,
    pub startup: &'input [String],
}

struct Module<'input> {
    input: &'input BazelInput,
    repository: String,
}

fn modules(inputs: &[BazelInput]) -> Vec<Module<'_>> {
    let is_module = |input: &&BazelInput| match input.source {
        BazelSource::ArchiveOverride
        | BazelSource::GitOverride
        | BazelSource::LocalOverride
        | BazelSource::Registry => true,
        BazelSource::Extension | BazelSource::HttpArchive | BazelSource::RepoRule => false,
    };
    let mut versions: BTreeMap<&str, usize> = BTreeMap::new();
    for input in inputs.iter().filter(is_module) {
        let seen = versions.entry(input.name.as_str()).or_default();
        *seen = seen.saturating_add(1);
    }
    inputs
        .iter()
        .filter(is_module)
        .map(|input| {
            let repository = if UNSUFFIXED_MODULES.contains(&input.name.as_str()) {
                input.name.clone()
            } else if versions.get(input.name.as_str()) > Some(&1) {
                format!("{}+{}", input.name, input.version)
            } else {
                format!("{}+", input.name)
            };
            Module { input, repository }
        })
        .collect()
}

fn built_from(input: &BazelInput, repository: &str, repositories: &BTreeSet<String>) -> bool {
    match input.source {
        BazelSource::ArchiveOverride
        | BazelSource::GitOverride
        | BazelSource::LocalOverride
        | BazelSource::Registry => repositories.contains(repository),
        BazelSource::Extension | BazelSource::HttpArchive | BazelSource::RepoRule => {
            let suffix = format!("+{}", input.name);
            repositories.iter().any(|found| found.ends_with(&suffix))
        }
    }
}

pub(crate) fn in_target_deps(
    inputs: &[BazelInput],
    repositories: &BTreeSet<String>,
) -> Vec<BazelInput> {
    let module_names: BTreeMap<ModuleKey, String> = modules(inputs)
        .into_iter()
        .map(|module| {
            let key = (module.input.name.clone(), module.input.version.clone());
            (key, module.repository)
        })
        .collect();
    let direct = |input: &BazelInput| {
        let key = (input.name.clone(), input.version.clone());
        let repository = module_names.get(&key).map_or("", String::as_str);
        built_from(input, repository, repositories)
    };
    let variants: BTreeSet<_> = inputs
        .iter()
        .filter(|input| direct(input))
        .filter_map(|input| input.variant.as_ref())
        .collect();
    inputs
        .iter()
        .filter(|input| {
            direct(input)
                || input
                    .variant
                    .as_ref()
                    .is_some_and(|variant| variants.contains(variant))
        })
        .cloned()
        .collect()
}

fn repositories_of(stdout: &[u8]) -> BTreeSet<String> {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|line| line.strip_prefix("@@"))
        .filter_map(|label| label.split_once("//"))
        .filter(|(repository, _)| !repository.is_empty())
        .map(|(repository, _)| repository.to_owned())
        .collect()
}

fn depended(result: io::Result<QueryResult>, command: &str) -> Result<Vec<u8>, DxError> {
    let result = result.map_err(|error| DxError::infra(format!("bazel {command}: {error}")))?;
    if result.code == Some(0) {
        return Ok(result.stdout);
    }
    let stderr = String::from_utf8_lossy(&result.stderr);
    let reason = stderr
        .lines()
        .find(|line| line.starts_with("ERROR:"))
        .or_else(|| stderr.lines().last())
        .unwrap_or("no output");
    Err(DxError::failure(format!(
        "cannot tell which Bazel modules your targets depend on, bazel {command} failed: {reason}"
    )))
}

fn is_followed(label: &str) -> bool {
    let Some(canonical) = label.strip_prefix("@@") else {
        return label.starts_with("//");
    };
    canonical.split_once("//").is_some_and(|(repository, _)| {
        repository.is_empty()
            || (!repository.starts_with('+') && repository.matches('+').count() == 1)
    })
}

fn answered(
    result: io::Result<QueryResult>,
    command: &str,
    accepted: &[i32],
) -> Result<Vec<u8>, DxError> {
    let result = result.map_err(|error| DxError::infra(format!("{command}: {error}")))?;
    if result.code.is_some_and(|code| accepted.contains(&code)) {
        return Ok(result.stdout);
    }
    let stderr = String::from_utf8_lossy(&result.stderr);
    Err(DxError::failure(format!(
        "{command} failed: {}",
        stderr.lines().last().unwrap_or("no output")
    )))
}

fn declared_kinds(stdout: &[u8]) -> Result<BTreeMap<String, BTreeSet<String>>, DxError> {
    let mut declared: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in stdout.split(|byte| *byte == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let target: Value = serde_json::from_slice(line)
            .map_err(|error| DxError::failure(format!("unreadable bazel query output: {error}")))?;
        let Some(rule) = target.get("rule") else {
            continue;
        };
        let Some(repository) = rule
            .get("location")
            .and_then(Value::as_str)
            .and_then(root_package_repository)
        else {
            continue;
        };
        let attributes = rule.get("attribute").and_then(Value::as_array);
        for attribute in attributes.into_iter().flatten() {
            let values: Vec<&Value> = match attribute.get("name").and_then(Value::as_str) {
                Some("license_kinds") => attribute
                    .get("stringListValue")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .collect(),
                Some("kind") => attribute.get("stringValue").into_iter().collect(),
                Some(_) | None => continue,
            };
            declared.entry(repository.clone()).or_default().extend(
                values
                    .into_iter()
                    .filter_map(Value::as_str)
                    .filter(|label| !label.is_empty())
                    .map(str::to_owned),
            );
        }
    }
    Ok(declared)
}

fn root_package_repository(location: &str) -> Option<String> {
    let file = location.rsplitn(3, ':').last()?;
    let package = Path::new(file).parent()?;
    if package.parent()?.file_name()? != "external" {
        return None;
    }
    Some(package.file_name()?.to_string_lossy().into_owned())
}

fn files_named(directory: &Path, prefixes: &[&str]) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_ascii_uppercase();
        if prefixes.iter().any(|prefix| name.starts_with(prefix))
            && !name.eq_ignore_ascii_case(POLICY_FILE)
            && entry.path().is_file()
        {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

fn bounded_text(path: &Path) -> io::Result<Option<String>> {
    if fs::metadata(path)?.len() > MAX_LICENSE_BYTES {
        return Ok(None);
    }
    fs::read(path).map(|bytes| Some(String::from_utf8_lossy(&bytes).into_owned()))
}

fn license_texts(directory: &Path, input: &BazelInput) -> io::Result<ModuleTexts> {
    let upstream = input
        .version
        .split_once(".bcr.")
        .map_or(input.version.as_str(), |(upstream, _)| upstream);
    let nested = directory.join(format!("{}-{upstream}", input.name));
    for root in [directory, nested.as_path()] {
        if root != directory && !root.is_dir() {
            continue;
        }
        let mut paths = files_named(root, &LICENSE_PREFIXES)?;
        if paths.is_empty() {
            paths = files_named(root, &FALLBACK_PREFIXES)?;
        }
        if paths.is_empty() {
            continue;
        }
        let files = paths
            .iter()
            .map(|path| {
                Ok(LicenseFile {
                    name: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    text: bounded_text(path)?.unwrap_or_default(),
                })
            })
            .collect::<io::Result<_>>()?;
        let readme = match READMES
            .iter()
            .map(|name| root.join(name))
            .find(|path| path.is_file())
        {
            Some(path) => bounded_text(&path)?,
            None => None,
        };
        return Ok(ModuleTexts { files, readme });
    }
    Ok(ModuleTexts::default())
}

impl ModuleSources<'_> {
    pub(crate) fn target_dep_repositories(
        &self,
        workspace: &Path,
        left_out: &[String],
    ) -> Result<BTreeSet<String>, DxError> {
        let every = "set(\"//...\")";
        let commands = format!("kind(\"{DX_COMMAND_KIND}\", {every})");
        let scope = if left_out.is_empty() {
            format!("{every} except {commands}")
        } else {
            format!(
                "{every} except {commands} except set({})",
                quote_set(left_out)
            )
        };
        let mut options = vec![
            "--notool_deps".to_owned(),
            "--consistent_labels".to_owned(),
            "--output=label".to_owned(),
        ];
        if self.offline {
            options.push("--repository_disable_download".to_owned());
        }
        let argv = |command: &str, targets: &[String]| {
            plan::bazel_argv(command, &options, &[], &[], targets, self.startup)
        };
        let queries = RepositoryOptionsQuery::new(self.queries, self.bazel_options);
        let cquery = argv("cquery", &[format!("deps({scope})")])?;
        let built = depended(queries.run_query(&cquery, workspace), "cquery")?;
        let mut found = repositories_of(&built);
        let query = argv("query", &[])?;
        let mut seen = BTreeSet::new();
        let mut expression = format!("deps({scope}, 1)");
        loop {
            let result = run_with_query_file(query.clone(), &expression, workspace, &queries);
            let reached = depended(result, "query")?;
            found.extend(repositories_of(&reached));
            let next: Vec<String> = String::from_utf8_lossy(&reached)
                .lines()
                .filter(|label| seen.insert((*label).to_owned()) && is_followed(label))
                .map(str::to_owned)
                .collect();
            if next.is_empty() {
                return Ok(found);
            }
            expression = format!("deps(set({}), 1)", quote_set(&next));
        }
    }

    pub(crate) fn licenses(
        &self,
        workspace: &Path,
        inputs: &[BazelInput],
    ) -> Result<ModuleLicenses, DxError> {
        let modules = modules(inputs);
        if modules.is_empty() {
            return Ok(ModuleLicenses::default());
        }
        let info = plan::bazel_argv(
            "info",
            &[],
            &[],
            &[],
            &["output_base".to_owned()],
            self.startup,
        )?;
        let output_base = answered(
            self.queries.run_info(&info, workspace),
            "bazel info output_base",
            &[0],
        )?;
        let external = Path::new(String::from_utf8_lossy(&output_base).trim()).join("external");
        let patterns: Vec<String> = modules
            .iter()
            .map(|module| format!("@@{}//:all", module.repository))
            .collect();
        let mut options = vec![
            "--keep_going".to_owned(),
            "--output=streamed_jsonproto".to_owned(),
        ];
        if self.offline {
            options.push("--repository_disable_download".to_owned());
        }
        let query = plan::bazel_argv(
            "query",
            &options,
            &[],
            &[],
            &[format!(
                "kind(\"{LICENSE_RULES}\", set({}))",
                patterns.join(" ")
            )],
            self.startup,
        )?;
        let queries = RepositoryOptionsQuery::new(self.queries, self.bazel_options);
        let stdout = answered(
            queries.run_query(&query, workspace),
            "bazel query of the module licenses",
            &[0, PARTIAL_QUERY],
        )?;
        let declared = declared_kinds(&stdout)?;
        let detector = LicenseDetector::new()?;
        let none = BTreeSet::new();
        let mut licenses = ModuleLicenses::default();
        for module in modules {
            let key = (module.input.name.clone(), module.input.version.clone());
            match license_texts(&external.join(&module.repository), module.input) {
                Ok(texts) => {
                    let kinds = declared.get(&module.repository).unwrap_or(&none);
                    let Detected {
                        candidates,
                        license,
                    } = detector.detect(kinds, &texts.files, texts.readme.as_deref());
                    let found = ModuleLicense {
                        candidates,
                        has_text: !texts.files.is_empty(),
                        license,
                    };
                    let _replaced = licenses.found.insert(key, found);
                }
                Err(_unreadable) => licenses.unread.push(format!("{}@{}", key.0, key.1)),
            }
        }
        Ok(licenses)
    }
}

#[cfg(test)]
#[path = "audit_bazel_licenses_tests.rs"]
mod audit_bazel_licenses_tests;
