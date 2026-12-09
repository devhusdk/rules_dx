extern crate alloc;

pub mod render;
pub mod runfiles_source;
pub mod workflows;

use alloc::collections::{BTreeMap, BTreeSet};
use core::error;
use core::fmt::{self, Write as _};
use dx_atomic_fs::path_io::PathIoError;

use serde::Deserialize;

pub use workflows::WorkflowError;

pub const UNSUPPORTED_PATH: &str = "cli/exec_reports/src/unsupported.json";

pub const UPDATE_COMMAND: &str = "bazel run //tools/docs/support_matrix:update";

const CI_WORKFLOW: &str = ".github/workflows/ci.yml";

pub const ROW_LABELS_PATH: &str = "tools/docs/support_matrix/row_labels.json";

pub const CONSUMER_LABELS_PATH: &str = "tools/docs/support_matrix/consumer_labels.json";

pub const ROW_TESTS_COMMAND: &str = "bazel run //tools/docs/support_matrix:row_tests -- <platform>";

#[derive(Debug)]
pub enum SupportMatrixError {
    Facts(serde_json::Error),
    FilteredConsumer {
        label: String,
    },
    Json {
        path: String,
        source: serde_json::Error,
    },
    ManifestEntries {
        row: String,
        test: String,
        platform: String,
        count: usize,
    },
    NotInRunfiles {
        path: String,
    },
    Read {
        path: String,
        source: PathIoError,
    },
    Runfiles(runfiles::RunfilesError),
    UndeclaredSuiteTest {
        row: String,
        test: String,
        platform: String,
    },
    UnknownPlatform {
        platform: String,
    },
    UnknownRow {
        labels_path: &'static str,
        tag: &'static str,
        row: String,
    },
    UnknownWorkflow {
        row: String,
        workflow: String,
    },
    UnqueriedLabel {
        row: String,
        label: String,
    },
    Workflow(WorkflowError),
}

impl fmt::Display for SupportMatrixError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Runfiles(ref source) => write!(f, "cannot open runfiles: {source}"),
            Self::NotInRunfiles { ref path } => write!(f, "{path} is not in the runfiles"),
            Self::Read {
                ref path,
                ref source,
            } => write!(
                f,
                "{source}; add {path} to the support_matrix data and export it"
            ),
            Self::Facts(ref source) => write!(f, "facts JSON is invalid: {source}"),
            Self::Json {
                ref path,
                ref source,
            } => write!(f, "{path} is invalid: {source}"),
            Self::Workflow(ref source) => source.fmt(f),
            Self::UnknownPlatform { ref platform } => write!(
                f,
                "languages.bzl or {CI_WORKFLOW} names platform {platform}, which {} does not list",
                workflows::HOSTS_TABLE
            ),
            Self::UnknownRow {
                labels_path,
                tag,
                ref row,
            } => write!(
                f,
                "{labels_path} lists {tag}{row}, which names no row in languages.bzl; run `{ROW_TESTS_COMMAND}`"
            ),
            Self::UnknownWorkflow {
                ref row,
                ref workflow,
            } => {
                write!(f, "row {row} names unknown workflow {workflow}")
            }
            Self::UnqueriedLabel { ref row, ref label } => write!(
                f,
                "{label} of row {row} is in no row_tests/<platform>.json; run `{ROW_TESTS_COMMAND}` on each platform"
            ),
            Self::FilteredConsumer { ref label } => write!(
                f,
                "{label} is filtered out of tag-selected CI jobs, so it cannot be a consumer test"
            ),
            Self::UndeclaredSuiteTest {
                ref row,
                ref test,
                ref platform,
            } => write!(
                f,
                "{row} {test} on {platform} runs but its suite declares no test; add a pending.bzl line or a not_applicable entry"
            ),
            Self::ManifestEntries {
                ref row,
                ref test,
                ref platform,
                ref count,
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
        match *self {
            Self::Runfiles(ref source) => Some(source),
            Self::Read { ref source, .. } => Some(source),
            Self::Facts(ref source) | Self::Json { ref source, .. } => Some(source),
            Self::Workflow(ref source) => Some(source),
            Self::NotInRunfiles { .. }
            | Self::UnknownPlatform { .. }
            | Self::UnknownRow { .. }
            | Self::UnknownWorkflow { .. }
            | Self::UnqueriedLabel { .. }
            | Self::FilteredConsumer { .. }
            | Self::UndeclaredSuiteTest { .. }
            | Self::ManifestEntries { .. } => None,
        }
    }
}
impl From<WorkflowError> for SupportMatrixError {
    #[inline]
    fn from(source: WorkflowError) -> Self {
        Self::Workflow(source)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct PlatformFact {
    #[serde(default)]
    pub constraints: Vec<String>,
    pub cpu: String,
    pub id: String,
    pub os: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Row {
    #[serde(default)]
    pub dead_code: Option<Vec<String>>,
    #[serde(default)]
    pub doc: Option<String>,
    #[serde(default)]
    pub doc_not_applicable: BTreeMap<String, String>,
    pub families: Vec<String>,
    #[serde(default)]
    pub identity: Identity,
    pub name: String,
    pub section: String,
    pub title: String,
    pub workflows: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Identity {
    #[serde(default)]
    pub coverage: String,
    #[serde(default)]
    pub driver: String,
    #[serde(default)]
    pub platform_probes: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ConformanceEntry {
    pub capability: String,
    #[serde(default)]
    pub label: String,
    pub lang: String,
    pub platform: String,
    pub reason: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Conformance {
    pub entries: Vec<ConformanceEntry>,
    pub platforms: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Support {
    pub capability: String,
    pub family: String,
    pub platforms: Vec<String>,
    pub tool: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Facts {
    #[serde(default)]
    pub api_compat_tools: BTreeMap<String, String>,
    #[serde(default)]
    pub bench: BTreeMap<String, String>,
    #[serde(default)]
    pub compiler_blockers: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub conformance: Conformance,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    #[serde(default)]
    pub fuzz: BTreeMap<String, String>,
    #[serde(default)]
    pub not_applicable: BTreeMap<String, BTreeMap<String, String>>,
    pub not_languages: Vec<String>,
    #[serde(default)]
    pub platform_not_applicable: BTreeMap<String, BTreeMap<String, String>>,
    pub platforms: Vec<PlatformFact>,
    pub quality: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub rows: Vec<Row>,
    pub sections: Vec<String>,
    pub support: Vec<Support>,
    #[serde(default)]
    pub tool_not_applicable: ToolNotApplicable,
    #[serde(default)]
    pub unsupported_constraints: BTreeMap<String, String>,
}

pub trait Source {
    fn read(&self, path: &str) -> Result<String, SupportMatrixError>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowPlatforms {
    pub build: Vec<String>,
    pub consumer: Vec<String>,
}

pub type ToolNotApplicable =
    BTreeMap<String, BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>>;

pub type RowTests = BTreeMap<String, Vec<String>>;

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
            let mut found_tags = None;
            for platform in &self.platforms {
                if let Some(found) = self
                    .row_tests
                    .get(platform)
                    .and_then(|tests| tests.get(label))
                {
                    found_tags = Some(found);
                }
            }
            let Some(tags) = found_tags else {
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

#[inline]
pub fn parse_facts(text: &str) -> Result<Facts, SupportMatrixError> {
    serde_json::from_str(text).map_err(SupportMatrixError::Facts)
}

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

#[inline]
pub fn read_row_labels(
    source: &dyn Source,
) -> Result<BTreeMap<String, Vec<String>>, SupportMatrixError> {
    read_labels(source, ROW_LABELS_PATH)
}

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
    serde_json::from_str(&text).map_err(|err| SupportMatrixError::Json {
        path: path.to_owned(),
        source: err,
    })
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
        check,
        extra,
        platforms: ids.iter().map(|id| (*id).to_owned()).collect(),
        row_tests: read_row_tests(facts, source)?,
        tag_jobs,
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
                match *entries.as_slice() {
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

#[inline]
pub fn generate(facts_json: &str, source: &dyn Source) -> Result<String, SupportMatrixError> {
    let facts = parse_facts(facts_json)?;
    check_conformance(&facts)?;
    let platforms = row_platforms(&facts, source)?;
    Ok(render::render(&facts, &platforms))
}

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
        if let Some(old_line) = old {
            writeln!(out, "-{}: {old_line}", index + 1).unwrap_or_default();
        }
        if let Some(new_line) = new {
            writeln!(out, "+{}: {new_line}", index + 1).unwrap_or_default();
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
