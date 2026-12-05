//! The crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// The `render` module.
pub mod render;
/// The `runfiles_source` module.
pub mod runfiles_source;
/// The `workflows` module.
pub mod workflows;

use core::error;
use dx_atomic_fs::path_io::PathIoError;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};

use serde::Deserialize;

pub use workflows::WorkflowError;

/// The `SupportMatrixError` enum.
#[derive(Debug)]
pub enum SupportMatrixError {
    /// The `Runfiles` variant.
    Runfiles(runfiles::RunfilesError),
    /// The `NotInRunfiles` variant.
    NotInRunfiles {
        /// The `path` field.
        path: String,
    },
    /// The `Read` variant.
    Read {
        /// The `path` field.
        path: String,
        /// The `source` field.
        source: PathIoError,
    },
    /// The `Facts` variant.
    Facts(serde_json::Error),
    /// The `Json` variant.
    Json {
        /// The `path` field.
        path: String,
        /// The `source` field.
        source: serde_json::Error,
    },
    /// The `Workflow` variant.
    Workflow(WorkflowError),
    /// The `UnknownPlatform` variant.
    UnknownPlatform {
        /// The `platform` field.
        platform: String,
    },
    /// The `UnknownRow` variant.
    UnknownRow {
        /// The `labels_path` field.
        labels_path: &'static str,
        /// The `tag` field.
        tag: &'static str,
        /// The `row` field.
        row: String,
    },
    /// The `UnknownWorkflow` variant.
    UnknownWorkflow {
        /// The `row` field.
        row: String,
        /// The `workflow` field.
        workflow: String,
    },
    /// The `UnqueriedLabel` variant.
    UnqueriedLabel {
        /// The `row` field.
        row: String,
        /// The `label` field.
        label: String,
    },
    /// The `FilteredConsumer` variant.
    FilteredConsumer {
        /// The `label` field.
        label: String,
    },
    /// The `UndeclaredSuiteTest` variant.
    UndeclaredSuiteTest {
        /// The `row` field.
        row: String,
        /// The `test` field.
        test: String,
        /// The `platform` field.
        platform: String,
    },
    /// The `ManifestEntries` variant.
    ManifestEntries {
        /// The `row` field.
        row: String,
        /// The `test` field.
        test: String,
        /// The `platform` field.
        platform: String,
        /// The `count` field.
        count: usize,
    },
}

impl fmt::Display for SupportMatrixError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Runfiles(source) => write!(f, "cannot open runfiles: {source}"),
            Self::NotInRunfiles { path } => write!(f, "{path} is not in the runfiles"),
            Self::Read { path, source } => write!(
                f,
                "{source}; add {path} to the support_matrix data and export it"
            ),
            Self::Facts(source) => write!(f, "facts JSON is invalid: {source}"),
            Self::Json { path, source } => write!(f, "{path} is invalid: {source}"),
            Self::Workflow(source) => source.fmt(f),
            Self::UnknownPlatform { platform } => write!(
                f,
                "languages.bzl or {CI_WORKFLOW} names platform {platform}, which {} does not list",
                workflows::HOSTS_TABLE
            ),
            Self::UnknownRow {
                labels_path,
                tag,
                row,
            } => write!(
                f,
                "{labels_path} lists {tag}{row}, which names no row in languages.bzl; run `{ROW_TESTS_COMMAND}`"
            ),
            Self::UnknownWorkflow { row, workflow } => {
                write!(f, "row {row} names unknown workflow {workflow}")
            }
            Self::UnqueriedLabel { row, label } => write!(
                f,
                "{label} of row {row} is in no row_tests/<platform>.json; run `{ROW_TESTS_COMMAND}` on each platform"
            ),
            Self::FilteredConsumer { label } => write!(
                f,
                "{label} is filtered out of tag-selected CI jobs, so it cannot be a consumer test"
            ),
            Self::UndeclaredSuiteTest {
                row,
                test,
                platform,
            } => write!(
                f,
                "{row} {test} on {platform} runs but its suite declares no test; add a pending.bzl line or a not_applicable entry"
            ),
            Self::ManifestEntries {
                row,
                test,
                platform,
                count,
            } => write!(
                f,
                "{row} {test} on {platform} has {count} conformance manifest entries, want 1; add a pending.bzl line or a not_applicable entry"
            ),
        }
    }
}

impl error::Error for SupportMatrixError {
    #[inline]
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Runfiles(source) => Some(source),
            Self::Read { source, path: _ } => Some(source),
            Self::Facts(source) | Self::Json { source, path: _ } => Some(source),
            Self::Workflow(source) => Some(source),
            Self::NotInRunfiles { path: _ }
            | Self::UnknownPlatform { platform: _ }
            | Self::UnknownRow {
                labels_path: _,
                tag: _,
                row: _,
            }
            | Self::UnknownWorkflow {
                row: _,
                workflow: _,
            }
            | Self::UnqueriedLabel { row: _, label: _ }
            | Self::FilteredConsumer { label: _ }
            | Self::UndeclaredSuiteTest {
                row: _,
                test: _,
                platform: _,
            }
            | Self::ManifestEntries {
                row: _,
                test: _,
                platform: _,
                count: _,
            } => None,
        }
    }
}

impl From<WorkflowError> for SupportMatrixError {
    #[inline]
    fn from(source: WorkflowError) -> Self {
        Self::Workflow(source)
    }
}

/// The `UNSUPPORTED_PATH` constant.
pub const UNSUPPORTED_PATH: &str = "cli/exec_reports/src/unsupported.json";

/// The `UPDATE_COMMAND` constant.
pub const UPDATE_COMMAND: &str = "bazel run //tools/docs/support_matrix:update";

const CI_WORKFLOW: &str = ".github/workflows/ci.yml";

/// The `ROW_LABELS_PATH` constant.
pub const ROW_LABELS_PATH: &str = "tools/docs/support_matrix/row_labels.json";
/// The `CONSUMER_LABELS_PATH` constant.
pub const CONSUMER_LABELS_PATH: &str = "tools/docs/support_matrix/consumer_labels.json";
/// The `ROW_TESTS_COMMAND` constant.
pub const ROW_TESTS_COMMAND: &str = "bazel run //tools/docs/support_matrix:row_tests -- <platform>";

/// The `PlatformFact` struct.
#[derive(Clone, Debug, Deserialize)]
pub struct PlatformFact {
    /// The `constraints` field.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// The `cpu` field.
    pub cpu: String,
    /// The `id` field.
    pub id: String,
    /// The `os` field.
    pub os: String,
}

/// The `Row` struct.
#[derive(Clone, Debug, Deserialize)]
pub struct Row {
    /// The `dead_code` field.
    #[serde(default)]
    pub dead_code: Option<Vec<String>>,
    /// The `doc` field.
    #[serde(default)]
    pub doc: Option<String>,
    /// The `doc_not_applicable` field.
    #[serde(default)]
    pub doc_not_applicable: BTreeMap<String, String>,
    /// The `families` field.
    pub families: Vec<String>,
    /// The `identity` field.
    #[serde(default)]
    pub identity: Identity,
    /// The `name` field.
    pub name: String,
    /// The `section` field.
    pub section: String,
    /// The `title` field.
    pub title: String,
    /// The `workflows` field.
    pub workflows: Vec<String>,
}

/// The `Identity` struct.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Identity {
    /// The `coverage` field.
    #[serde(default)]
    pub coverage: String,
    /// The `driver` field.
    #[serde(default)]
    pub driver: String,
    /// The `platform_probes` field.
    #[serde(default)]
    pub platform_probes: BTreeMap<String, String>,
}

/// The `ConformanceEntry` struct.
#[derive(Clone, Debug, Deserialize)]
pub struct ConformanceEntry {
    /// The `capability` field.
    pub capability: String,
    /// The `label` field.
    #[serde(default)]
    pub label: String,
    /// The `lang` field.
    pub lang: String,
    /// The `platform` field.
    pub platform: String,
    /// The `reason` field.
    pub reason: String,
    /// The `status` field.
    pub status: String,
}

/// The `Conformance` struct.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Conformance {
    /// The `entries` field.
    pub entries: Vec<ConformanceEntry>,
    /// The `platforms` field.
    pub platforms: BTreeMap<String, Vec<String>>,
}

/// The `Support` struct.
#[derive(Clone, Debug, Deserialize)]
pub struct Support {
    /// The `capability` field.
    pub capability: String,
    /// The `family` field.
    pub family: String,
    /// The `platforms` field.
    pub platforms: Vec<String>,
    /// The `tool` field.
    pub tool: String,
}

/// The `Facts` struct.
#[derive(Clone, Debug, Deserialize)]
pub struct Facts {
    /// The `api_compat_tools` field.
    #[serde(default)]
    pub api_compat_tools: BTreeMap<String, String>,
    /// The `bench` field.
    #[serde(default)]
    pub bench: BTreeMap<String, String>,
    /// The `compiler_blockers` field.
    #[serde(default)]
    pub compiler_blockers: BTreeMap<String, BTreeMap<String, String>>,
    /// The `conformance` field.
    #[serde(default)]
    pub conformance: Conformance,
    /// The `dependencies` field.
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    /// The `fuzz` field.
    #[serde(default)]
    pub fuzz: BTreeMap<String, String>,
    /// The `not_applicable` field.
    #[serde(default)]
    pub not_applicable: BTreeMap<String, BTreeMap<String, String>>,
    /// The `not_languages` field.
    pub not_languages: Vec<String>,
    /// The `platform_not_applicable` field.
    #[serde(default)]
    pub platform_not_applicable: BTreeMap<String, BTreeMap<String, String>>,
    /// The `platforms` field.
    pub platforms: Vec<PlatformFact>,
    /// The `quality` field.
    pub quality: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// The `rows` field.
    pub rows: Vec<Row>,
    /// The `sections` field.
    pub sections: Vec<String>,
    /// The `support` field.
    pub support: Vec<Support>,
    /// The `tool_not_applicable` field.
    #[serde(default)]
    pub tool_not_applicable: ToolNotApplicable,
    /// The `unsupported_constraints` field.
    #[serde(default)]
    pub unsupported_constraints: BTreeMap<String, String>,
}

/// The `Source` trait.
pub trait Source {
    /// The `read` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    fn read(&self, path: &str) -> Result<String, SupportMatrixError>;
}

/// The `RowPlatforms` struct.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowPlatforms {
    /// The `build` field.
    pub build: Vec<String>,
    /// The `consumer` field.
    pub consumer: Vec<String>,
}

/// The `ToolNotApplicable` type.
pub type ToolNotApplicable =
    BTreeMap<String, BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>>;

/// The `parse_facts` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn parse_facts(text: &str) -> Result<Facts, SupportMatrixError> {
    serde_json::from_str(text).map_err(SupportMatrixError::Facts)
}

/// The `RowTests` type.
pub type RowTests = BTreeMap<String, Vec<String>>;

/// The `read_row_tests` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn read_row_tests(
    facts: &Facts,
    source: &dyn Source,
) -> Result<BTreeMap<String, RowTests>, SupportMatrixError> {
    let mut out = BTreeMap::new();
    for platform in &facts.platforms {
        let path = format!("tools/docs/support_matrix/row_tests/{}.json", platform.id);
        let tests: RowTests = serde_json::from_str(&source.read(&path)?)
            .map_err(|source| SupportMatrixError::Json { path, source })?;
        let _unused1 = out.insert(platform.id.clone(), tests);
    }
    Ok(out)
}

/// The `read_row_labels` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn read_row_labels(
    source: &dyn Source,
) -> Result<BTreeMap<String, Vec<String>>, SupportMatrixError> {
    read_labels(source, ROW_LABELS_PATH)
}

/// The `read_consumer_labels` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn read_consumer_labels(
    source: &dyn Source,
) -> Result<BTreeMap<String, Vec<String>>, SupportMatrixError> {
    read_labels(source, CONSUMER_LABELS_PATH)
}

fn read_labels(
    source: &dyn Source,
    path: &str,
) -> Result<BTreeMap<String, Vec<String>>, SupportMatrixError> {
    let text = source.read(path)?;
    serde_json::from_str(&text).map_err(|source| SupportMatrixError::Json {
        path: path.to_owned(),
        source,
    })
}

struct Context {
    check: workflows::CheckJob,
    extra: BTreeMap<String, (Vec<String>, String)>,
    platforms: Vec<String>,
    row_tests: BTreeMap<String, RowTests>,
    tag_jobs: BTreeMap<String, Vec<String>>,
}

impl Context {
    fn tested_on(&self, row: &Row, labels: &[String]) -> Result<Vec<String>, SupportMatrixError> {
        let mut on = BTreeSet::new();
        for label in labels {
            let mut tags = None;
            for platform in &self.platforms {
                if let Some(found) = self
                    .row_tests
                    .get(platform)
                    .and_then(|tests| tests.get(label))
                {
                    tags = Some(found);
                }
            }
            let Some(tags) = tags else {
                return Err(SupportMatrixError::UnqueriedLabel {
                    row: row.name.clone(),
                    label: label.clone(),
                });
            };
            if label.ends_with("_upstream")
                && tags.iter().any(|item| self.tag_jobs.contains_key(item))
            {
                return Err(SupportMatrixError::FilteredConsumer {
                    label: label.clone(),
                });
            }
            let manual = tags.iter().any(|tag| tag == "manual");
            for platform in &self.platforms {
                if !self
                    .row_tests
                    .get(platform)
                    .is_some_and(|tests| tests.contains_key(label))
                {
                    continue;
                }
                let skipped = tags.iter().any(|tag| self.check.skipped_tags.contains(tag));
                if !manual && !skipped && self.check.platforms.contains(platform) {
                    let _unused2 = on.insert(platform.clone());
                }
                for tag in tags {
                    if self
                        .tag_jobs
                        .get(tag)
                        .is_some_and(|platforms| platforms.contains(platform))
                    {
                        let _unused3 = on.insert(platform.clone());
                    }
                }
                for workflow in &row.workflows {
                    let Some((platforms, text)) = self.extra.get(workflow) else {
                        return Err(SupportMatrixError::UnknownWorkflow {
                            row: row.name.clone(),
                            workflow: workflow.clone(),
                        });
                    };
                    if platforms.contains(platform) && text.contains(label.as_str()) {
                        let _unused4 = on.insert(platform.clone());
                    }
                }
            }
        }
        Ok(self
            .platforms
            .iter()
            .filter(|platform| on.contains(*platform))
            .cloned()
            .collect())
    }
}

fn merge_tag_jobs(into: &mut BTreeMap<String, Vec<String>>, from: BTreeMap<String, Vec<String>>) {
    for (tag, on) in from {
        let entry = into.entry(tag).or_default();
        for platform in on {
            if !entry.contains(&platform) {
                entry.push(platform);
            }
        }
    }
}

/// The `row_platforms` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn row_platforms(
    facts: &Facts,
    source: &dyn Source,
) -> Result<BTreeMap<String, RowPlatforms>, SupportMatrixError> {
    let ci = source.read(CI_WORKFLOW)?;
    let runners = workflows::runner_platforms(
        workflows::HOSTS_TABLE,
        &source.read(workflows::HOSTS_TABLE)?,
    )?;
    let check = workflows::check_job(CI_WORKFLOW, &ci)?;
    let ids: Vec<&str> = facts
        .platforms
        .iter()
        .map(|path_value| path_value.id.as_str())
        .collect();
    let hosts: Vec<&str> = runners.values().map(String::as_str).collect();
    for platform in ids
        .iter()
        .copied()
        .chain(check.platforms.iter().map(String::as_str))
    {
        if !hosts.contains(&platform) {
            return Err(SupportMatrixError::UnknownPlatform {
                platform: platform.to_owned(),
            });
        }
    }
    let mut tag_jobs = BTreeMap::new();
    let mut extra = BTreeMap::new();
    for workflow in facts.rows.iter().flat_map(|row| row.workflows.iter()) {
        if extra.contains_key(workflow) {
            continue;
        }
        let path = format!(".github/workflows/{workflow}");
        let text = source.read(&path)?;
        let platforms = workflows::workflow_platforms(&path, &text, &runners)?;
        merge_tag_jobs(
            &mut tag_jobs,
            workflows::tag_job_platforms(&path, &text, &runners)?,
        );
        let _unused5 = extra.insert(workflow.clone(), (platforms, text));
    }
    let context = Context {
        platforms: ids.iter().map(|id| (*id).to_owned()).collect(),
        row_tests: read_row_tests(facts, source)?,
        check,
        tag_jobs,
        extra,
    };
    let row_labels = read_row_labels(source)?;
    for name in row_labels.keys() {
        if !facts.rows.iter().any(|row| &row.name == name) {
            return Err(SupportMatrixError::UnknownRow {
                labels_path: ROW_LABELS_PATH,
                tag: "row:",
                row: name.clone(),
            });
        }
    }
    let consumer_labels = read_consumer_labels(source)?;
    for name in consumer_labels.keys() {
        if !facts.rows.iter().any(|row| &row.name == name) {
            return Err(SupportMatrixError::UnknownRow {
                labels_path: CONSUMER_LABELS_PATH,
                tag: "consumer-row:",
                row: name.clone(),
            });
        }
    }
    let mut out = BTreeMap::new();
    for row in &facts.rows {
        let labels = row_labels.get(&row.name).map_or(&[][..], Vec::as_slice);
        let consumers = consumer_labels
            .get(&row.name)
            .map_or(&[][..], Vec::as_slice);
        let _unused6 = out.insert(
            row.name.clone(),
            RowPlatforms {
                build: context.tested_on(row, labels)?,
                consumer: context.tested_on(row, consumers)?,
            },
        );
    }
    Ok(out)
}

/// The `check_conformance` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn check_conformance(facts: &Facts) -> Result<(), SupportMatrixError> {
    let every = vec!["*".to_owned()];
    for row in facts.rows.iter().filter(|row| row.section == "languages") {
        let platforms = match facts.conformance.platforms.get(&row.name) {
            None => continue,
            Some(ids) if ids.is_empty() => &every,
            Some(ids) => ids,
        };
        for test in render::SUITE_TESTS {
            for platform in platforms {
                let entries: Vec<_> = facts
                    .conformance
                    .entries
                    .iter()
                    .filter(|err| {
                        err.lang == row.name && err.capability == test && &err.platform == platform
                    })
                    .collect();
                match entries.as_slice() {
                    [entry] if entry.status != "run" || !entry.label.is_empty() => {}
                    [_] => {
                        return Err(SupportMatrixError::UndeclaredSuiteTest {
                            row: row.name.clone(),
                            test: (*test).to_owned(),
                            platform: platform.clone(),
                        });
                    }
                    _ => {
                        return Err(SupportMatrixError::ManifestEntries {
                            row: row.name.clone(),
                            test: (*test).to_owned(),
                            platform: platform.clone(),
                            count: entries.len(),
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

/// The `generate` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn generate(facts_json: &str, source: &dyn Source) -> Result<String, SupportMatrixError> {
    let facts = parse_facts(facts_json)?;
    check_conformance(&facts)?;
    let platforms = row_platforms(&facts, source)?;
    Ok(render::render(&facts, &platforms))
}

/// The `unsupported_json` function.
#[must_use]
#[inline]
pub fn unsupported_json(facts: &Facts) -> String {
    let mut out = serde_json::Map::new();
    for row in &facts.rows {
        let (Some(label), Some(reasons)) = (
            facts.unsupported_constraints.get(&row.name),
            facts.platform_not_applicable.get(&row.name),
        ) else {
            continue;
        };
        let platforms: serde_json::Map<String, serde_json::Value> = facts
            .platforms
            .iter()
            .filter_map(|platform| {
                let reason = reasons.get(&platform.id)?;
                Some((platform.id.clone(), reason.clone().into()))
            })
            .collect();
        let _unused7 = out.insert(
            label.clone(),
            serde_json::json!({"title": row.title, "platforms": platforms}),
        );
    }
    let mut text = serde_json::to_string_pretty(&out).unwrap_or_default();
    text.push('\n');
    text
}

/// The `diff` function.
#[must_use]
#[inline]
pub fn diff(have: &str, want: &str) -> Option<String> {
    if have == want {
        return None;
    }
    let have_lines: Vec<&str> = have.lines().collect();
    let want_lines: Vec<&str> = want.lines().collect();
    let mut out = String::new();
    for index in 0..have_lines.len().max(want_lines.len()) {
        let (old, new) = (have_lines.get(index), want_lines.get(index));
        if old == new {
            continue;
        }
        if let Some(old) = old {
            writeln!(out, "-{}: {old}", index + 1).unwrap_or_default();
        }
        if let Some(new) = new {
            writeln!(out, "+{}: {new}", index + 1).unwrap_or_default();
        }
    }
    if out.is_empty() {
        out.push_str("line endings differ\n");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_json_lists_declared_reasons() {
        let facts = parse_facts(
            r#"{
              "platforms": [{"id": "a", "os": "x", "cpu": "y"}, {"id": "b", "os": "x", "cpu": "z"}],
              "sections": [],
              "rows": [
                {"name": "hs", "title": "Haskell", "section": "languages", "families": [],
                 "workflows": []},
                {"name": "go", "title": "Go", "section": "languages", "families": [],
                 "workflows": []}
              ],
              "quality": {}, "support": [],
              "platform_not_applicable": {"hs": {"b": "no bindist"}, "go": {"a": "x"}},
              "unsupported_constraints": {"hs": "//core/platforms:haskell_unsupported"},
              "not_languages": []
            }"#,
        )
        .expect("facts");
        assert_eq!(
            unsupported_json(&facts),
            "{\n  \"//core/platforms:haskell_unsupported\": {\n    \"platforms\": {\n      \"b\": \"no bindist\"\n    },\n    \"title\": \"Haskell\"\n  }\n}\n"
        );
    }

    #[test]
    fn diff_names_changed_lines() {
        assert_eq!(diff("a\nb\n", "a\nb\n"), None);
        assert_eq!(diff("a\nb\n", "a\nc\n").expect("diff"), "-2: b\n+2: c\n");
    }
}
