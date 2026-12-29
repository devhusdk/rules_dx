use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dx_audit::license_detect::{LicenseDetector, LicenseFile};
use dx_audit::locks::{BazelInput, BazelSource};
use dx_error::DxError;
use dx_plan::plan;
use dx_plan::resolve::{QueryResult, QueryRunner, RepositoryOptionsQuery};
use serde_json::Value;

const LICENSE_RULES: &str = "^_?license rule$";
const LICENSE_PREFIXES: [&str; 4] = ["LICENSE", "LICENCE", "COPYING", "UNLICENSE"];
const FALLBACK_PREFIXES: [&str; 1] = ["COPYRIGHT"];
const MAX_LICENSE_BYTES: u64 = 512 * 1024;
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
        if prefixes.iter().any(|prefix| name.starts_with(prefix)) && entry.path().is_file() {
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
                    let found = ModuleLicense {
                        candidates: detector.candidates(kinds, &texts.files),
                        has_text: !texts.files.is_empty(),
                        license: detector.conclude(kinds, &texts.files, texts.readme.as_deref()),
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
