use core::fmt;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

/// The `HOSTS_TABLE` constant.
pub const HOSTS_TABLE: &str = "tools/ci/input_validation/hosts.txt";

const HOSTS_WORKFLOW: &str = "./.github/workflows/hosts.yml";

const HOSTS_PLATFORMS: &str = "needs.hosts.outputs.platforms";

/// The `WorkflowError` struct.
#[derive(Debug)]
pub struct WorkflowError {
    /// The `path` field.
    pub path: String,
    /// The `problem` field.
    pub problem: Problem,
}

/// The `Problem` enum.
#[derive(Debug)]
pub enum Problem {
    /// The `CheckList` variant.
    CheckList(serde_json::Error),
    /// The `HostLine` variant.
    HostLine(String),
    /// The `MatrixExclude` variant.
    MatrixExclude {
        /// The workflow job.
        job: String,
    },
    /// The `MatrixPlatform` variant.
    MatrixPlatform {
        /// The workflow job.
        job: String,
    },
    /// The `NoJobs` variant.
    NoJobs,
    /// The `NoMatrixInclude` variant.
    NoMatrixInclude {
        /// The workflow job.
        job: String,
    },
    /// The `NoRunsOn` variant.
    NoRunsOn {
        /// The workflow job.
        job: String,
    },
    /// The `NotList` variant.
    NotList(&'static str),
    /// The `NotString` variant.
    NotString(&'static str),
    /// The `PlatformWithoutRunner` variant.
    PlatformWithoutRunner {
        /// The workflow job.
        job: String,
        /// The platform that has no runner.
        platform: String,
    },
    /// The `TagPattern` variant.
    TagPattern {
        /// The workflow job.
        job: String,
        /// The tag pattern.
        tag: String,
    },
    /// The `UnknownRunner` variant.
    UnknownRunner {
        /// The workflow job.
        job: String,
        /// The runner label that is not recognized.
        label: String,
    },
    /// The `UnterminatedTag` variant.
    UnterminatedTag {
        /// The workflow job.
        job: String,
    },
    /// The `Yaml` variant.
    Yaml(yaml_serde::Error),
}

impl fmt::Display for Problem {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Yaml(ref source) => write!(f, "not valid workflow YAML: {source}"),
            Self::NotString(field) => write!(f, "{field} is not a string"),
            Self::NotList(field) => write!(f, "{field} is not a list"),
            Self::CheckList(ref source) => {
                write!(f, "a check platform list is not a JSON list: {source}")
            }
            Self::HostLine(ref line) => write!(f, "host line {line:?} is not `platform runner`"),
            Self::MatrixPlatform { ref job } => write!(
                f,
                "job {job} runs on matrix.platform, but its matrix.platform is neither {HOSTS_PLATFORMS} nor a list of hosts"
            ),
            Self::NoJobs => f.write_str("declares no jobs"),
            Self::NoRunsOn { ref job } => write!(f, "job {job} has no string runs-on"),
            Self::UnknownRunner { ref job, ref label } => write!(
                f,
                "job {job} runs on {label}, which no host in {HOSTS_TABLE} uses"
            ),
            Self::UnterminatedTag { ref job } => {
                write!(f, "job {job} has an unterminated attr(tags,")
            }
            Self::TagPattern { ref job, ref tag } => write!(
                f,
                "job {job} selects tests by tag pattern {tag:?}, which the support matrix reader does not understand"
            ),
            Self::NoMatrixInclude { ref job } => write!(f, "job {job} has no matrix.include"),
            Self::MatrixExclude { ref job } => write!(
                f,
                "job {job} has matrix.exclude, so the reader cannot tell which cells run"
            ),
            Self::PlatformWithoutRunner {
                ref job,
                ref platform,
            } => write!(
                f,
                "job {job} has platform {platform} with no matrix.include runner"
            ),
        }
    }
}

impl fmt::Display for WorkflowError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.problem)
    }
}

impl core::error::Error for WorkflowError {
    #[inline]
    fn cause(&self) -> Option<&dyn core::error::Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &'static str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self.problem {
            Problem::Yaml(ref source) => Some(source),
            Problem::CheckList(ref source) => Some(source),
            Problem::NotString(_)
            | Problem::NotList(_)
            | Problem::HostLine(_)
            | Problem::MatrixPlatform { .. }
            | Problem::NoJobs
            | Problem::NoRunsOn { .. }
            | Problem::UnknownRunner { .. }
            | Problem::UnterminatedTag { .. }
            | Problem::TagPattern { .. }
            | Problem::NoMatrixInclude { .. }
            | Problem::MatrixExclude { .. }
            | Problem::PlatformWithoutRunner { .. } => None,
        }
    }
}

/// The `CheckJob` struct.
#[derive(Debug)]
pub struct CheckJob {
    /// The `platforms` field.
    pub platforms: Vec<String>,
    /// The `skipped_tags` field.
    pub skipped_tags: Vec<String>,
}
fn error(path: &str, problem: Problem) -> WorkflowError {
    WorkflowError {
        path: path.to_owned(),
        problem,
    }
}
fn field<'input>(value: &'input Value, key: &str) -> &'input Value {
    static NULL: Value = Value::Null;
    value.get(key).unwrap_or(&NULL)
}

fn document(path: &str, text: &str) -> Result<Value, WorkflowError> {
    yaml_serde::from_str(text).map_err(|source| error(path, Problem::Yaml(source)))
}

/// The `check_job` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn check_job(path: &str, text: &str) -> Result<CheckJob, WorkflowError> {
    let document = document(path, text)?;
    let job = field(field(&document, "jobs"), "check");
    let Some(axis) = field(field(field(job, "strategy"), "matrix"), "platform").as_str() else {
        return Err(error(
            path,
            Problem::NotString("jobs.check.strategy.matrix.platform"),
        ));
    };
    let mut platforms = Vec::new();
    for list in axis
        .split('\'')
        .skip(1)
        .step_by(2)
        .filter(|quoted| quoted.starts_with('['))
    {
        let listed: Vec<String> =
            serde_json::from_str(list).map_err(|source| error(path, Problem::CheckList(source)))?;
        for platform in listed {
            if !platforms.contains(&platform) {
                platforms.push(platform);
            }
        }
    }
    let mut skipped: Option<Vec<String>> = None;
    for value in field(job, "env")
        .as_object()
        .into_iter()
        .flat_map(|env| env.values())
    {
        let Some(env_text) = value.as_str() else {
            continue;
        };
        for filter in env_text.split("--test_tag_filters=").skip(1) {
            let excluded: Vec<String> = filter
                .split(|ch: char| ch.is_whitespace() || ch == '\'')
                .next()
                .unwrap_or_default()
                .split(',')
                .filter_map(|tag| tag.strip_prefix('-'))
                .map(str::to_owned)
                .collect();
            skipped = Some(match skipped {
                None => excluded,
                Some(kept) => kept
                    .into_iter()
                    .filter(|tag| excluded.contains(tag))
                    .collect(),
            });
        }
    }
    Ok(CheckJob {
        platforms,
        skipped_tags: skipped.unwrap_or_default(),
    })
}

/// Every platform in the host table, sorted, for jobs that read the whole table.
fn every_host(runners: &BTreeMap<String, String>) -> Vec<String> {
    let hosts: BTreeSet<&String> = runners.values().collect();
    hosts.into_iter().cloned().collect()
}

/// Maps each runner label in the host table to its platform.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn runner_platforms(path: &str, text: &str) -> Result<BTreeMap<String, String>, WorkflowError> {
    let mut runners = BTreeMap::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let mut fields = line.split_whitespace();
        let (Some(platform), Some(runner), None) = (fields.next(), fields.next(), fields.next())
        else {
            return Err(error(path, Problem::HostLine(line.to_owned())));
        };
        let _unused1 = runners.insert(runner.to_owned(), platform.to_owned());
    }
    Ok(runners)
}

fn calls_hosts(job: &Value) -> bool {
    field(job, "uses").as_str() == Some(HOSTS_WORKFLOW)
}

/// The hosts a `runs-on: ...[matrix.platform]` job runs on.
fn matrix_platforms(
    path: &str,
    id: &str,
    job: &Value,
    runners: &BTreeMap<String, String>,
) -> Result<Vec<String>, WorkflowError> {
    let axis = field(field(field(job, "strategy"), "matrix"), "platform");
    if axis
        .as_str()
        .is_some_and(|text| text.contains(HOSTS_PLATFORMS))
    {
        return Ok(every_host(runners));
    }
    let mut platforms = Vec::new();
    for value in axis.as_array().into_iter().flatten() {
        let Some(platform) = value
            .as_str()
            .filter(|path_value| runners.values().any(|handle| handle == path_value))
        else {
            return Err(error(path, Problem::MatrixPlatform { job: id.to_owned() }));
        };
        platforms.push(platform.to_owned());
    }
    if platforms.is_empty() {
        return Err(error(path, Problem::MatrixPlatform { job: id.to_owned() }));
    }
    Ok(platforms)
}

fn runner_label(runs_on: &str) -> &str {
    let Some(expression) = runs_on
        .strip_prefix("${{")
        .and_then(|rest| rest.strip_suffix("}}"))
    else {
        return runs_on;
    };
    let Some((_, fallback)) = expression.rsplit_once("||") else {
        return runs_on;
    };
    fallback.trim().trim_matches('\'')
}

/// The `workflow_platforms` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn workflow_platforms(
    path: &str,
    text: &str,
    runners: &BTreeMap<String, String>,
) -> Result<Vec<String>, WorkflowError> {
    let document = document(path, text)?;
    let Some(jobs) = field(&document, "jobs").as_object() else {
        return Err(error(path, Problem::NoJobs));
    };
    let mut platforms = Vec::new();
    for (id, job) in jobs {
        if calls_hosts(job) {
            continue;
        }
        let Some(runs_on) = field(job, "runs-on").as_str() else {
            return Err(error(path, Problem::NoRunsOn { job: id.clone() }));
        };
        if runs_on.contains("matrix.platform") {
            for platform in runners.values() {
                if !platforms.contains(platform) {
                    platforms.push(platform.clone());
                }
            }
            continue;
        }
        let label = runner_label(runs_on);
        if label == "ubuntu-slim" {
            continue;
        }
        let Some(platform) = runners.get(label) else {
            return Err(error(
                path,
                Problem::UnknownRunner {
                    job: id.clone(),
                    label: label.to_owned(),
                },
            ));
        };
        if !platforms.contains(platform) {
            platforms.push(platform.clone());
        }
    }
    Ok(platforms)
}

/// The `tag_job_platforms` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn tag_job_platforms(
    path: &str,
    text: &str,
    runners: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<String>>, WorkflowError> {
    let document = document(path, text)?;
    let Some(jobs) = field(&document, "jobs").as_object() else {
        return Ok(BTreeMap::new());
    };
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, job) in jobs {
        let mut tags = Vec::new();
        for step in field(job, "steps").as_array().into_iter().flatten() {
            let Some(run) = field(step, "run").as_str() else {
                continue;
            };
            let mut rest = run;
            while let Some((before, after)) = rest.split_once("attr(tags,") {
                rest = after;
                let Some((tag, _)) = rest.split_once(',') else {
                    return Err(error(path, Problem::UnterminatedTag { job: id.clone() }));
                };
                if before.trim_end().ends_with("except") {
                    continue;
                }
                let trimmed = tag.trim();
                if trimmed.is_empty()
                    || !trimmed
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
                {
                    return Err(error(
                        path,
                        Problem::TagPattern {
                            job: id.clone(),
                            tag: trimmed.to_owned(),
                        },
                    ));
                }
                tags.push(trimmed.to_owned());
            }
        }
        if tags.is_empty() {
            continue;
        }
        let Some(runs_on) = field(job, "runs-on").as_str() else {
            return Err(error(path, Problem::NoRunsOn { job: id.clone() }));
        };
        let platforms = if runs_on.contains("matrix.platform") {
            matrix_platforms(path, id, job, runners)?
        } else {
            label_platforms(path, id, job, runs_on, runners)?
        };
        for platform in platforms {
            for tag in &tags {
                let entry = out.entry(tag.clone()).or_default();
                if !entry.contains(&platform) {
                    entry.push(platform.clone());
                }
            }
        }
    }
    Ok(out)
}

/// The hosts a job runs on when it names runner labels, directly or through matrix.include.
fn label_platforms(
    path: &str,
    id: &str,
    job: &Value,
    runs_on: &str,
    runners: &BTreeMap<String, String>,
) -> Result<Vec<String>, WorkflowError> {
    let job_id = id.to_owned();
    let labels: Vec<String> = if runs_on.trim() == "${{ matrix.runner }}" {
        let Some(include) = field(field(field(job, "strategy"), "matrix"), "include").as_array()
        else {
            return Err(error(path, Problem::NoMatrixInclude { job: job_id }));
        };
        let matrix = field(field(job, "strategy"), "matrix");
        if !field(matrix, "exclude").is_null() {
            return Err(error(path, Problem::MatrixExclude { job: job_id }));
        }
        if let Some(axis) = field(matrix, "platform").as_array() {
            for value in axis {
                let covered = include.iter().any(|entry| {
                    field(entry, "platform") == value && field(entry, "runner").as_str().is_some()
                });
                if !covered {
                    return Err(error(
                        path,
                        Problem::PlatformWithoutRunner {
                            job: job_id,
                            platform: value.to_string(),
                        },
                    ));
                }
            }
        }
        include
            .iter()
            .filter_map(|entry| field(entry, "runner").as_str().map(str::to_owned))
            .collect()
    } else {
        vec![runner_label(runs_on).to_owned()]
    };
    labels
        .into_iter()
        .map(|label| {
            runners.get(&label).cloned().ok_or_else(|| {
                error(
                    path,
                    Problem::UnknownRunner {
                        job: job_id.clone(),
                        label,
                    },
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTS: &str = "linux_x86_64 ubuntu-latest\nmacos_arm64 macos-15\n";

    const CI: &str = r#"
jobs:
  check:
    strategy:
      matrix:
        platform: ${{ fromJSON(github.event_name == 'pull_request' && '["linux_x86_64"]' || '["linux_x86_64","macos_arm64"]') }}
    env:
      TESTS: ${{ github.event_name == 'pull_request' && '--test_tag_filters=-a,-nested --build_tag_filters=-nested' || '--test_tag_filters=-a,-b' }}
"#;

    fn hosts() -> BTreeMap<String, String> {
        runner_platforms(HOSTS_TABLE, HOSTS).expect("runners")
    }

    #[test]
    fn reads_the_check_platforms_and_skipped_tags() {
        let check = check_job("ci.yml", CI).expect("check");
        assert_eq!(check.platforms, ["linux_x86_64", "macos_arm64"]);
        assert_eq!(check.skipped_tags, ["a"]);
    }

    #[test]
    fn rejects_a_check_list_that_is_not_json() {
        let broken = CI.replace("'[\"linux_x86_64\"]'", "'[linux_x86_64]'");
        let error = check_job("ci.yml", &broken).expect_err("not json");
        assert!(matches!(error.problem, Problem::CheckList(_)), "{error}");
    }

    #[test]
    fn reads_the_runner_map() {
        assert_eq!(hosts()["macos-15"], "macos_arm64");
        let error = runner_platforms(HOSTS_TABLE, "macos_arm64\n").expect_err("no runner");
        assert!(matches!(error.problem, Problem::HostLine(_)), "{error}");
    }

    #[test]
    fn skips_the_hosts_call() {
        assert_eq!(
            workflow_platforms(
                "ci.yml",
                "jobs:\n  hosts:\n    uses: ./.github/workflows/hosts.yml\n",
                &hosts()
            )
            .expect("platforms"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn reads_hosts_matrix_tag_jobs() {
        let text = "jobs:\n  c:\n    runs-on: ${{ fromJSON(needs.hosts.outputs.runners)[matrix.platform] }}\n    strategy:\n      matrix:\n        platform: ${{ fromJSON(needs.hosts.outputs.platforms) }}\n    steps:\n      - run: bazel query 'attr(tags, t_1, //...)'\n";
        let jobs = tag_job_platforms("ci.yml", text, &hosts()).expect("jobs");
        assert_eq!(jobs["t_1"], ["linux_x86_64", "macos_arm64"]);
        let listed = text.replace(
            "${{ fromJSON(needs.hosts.outputs.platforms) }}",
            "[macos_arm64]",
        );
        let listed_jobs = tag_job_platforms("ci.yml", &listed, &hosts()).expect("jobs");
        assert_eq!(listed_jobs["t_1"], ["macos_arm64"]);
        let unknown = listed.replace("[macos_arm64]", "[macos_powerpc]");
        let error = tag_job_platforms("ci.yml", &unknown, &hosts()).expect_err("unknown");
        assert!(
            matches!(error.problem, Problem::MatrixPlatform { .. }),
            "{error}"
        );
    }

    #[test]
    fn maps_an_extra_workflow_runner() {
        let runners = hosts();
        let extra = "jobs:\n  apple:\n    runs-on: ${{ inputs.runner || 'macos-15' }}\n";
        assert_eq!(
            workflow_platforms("evidence.yml", extra, &runners).expect("platforms"),
            ["macos_arm64"]
        );
    }

    #[test]
    fn maps_a_matrix_runner_to_every_platform() {
        let runners = hosts();
        let extra = "jobs:\n  evidence:\n    runs-on: ${{ fromJSON(needs.validate.outputs.runners)[matrix.platform] }}\n";
        let platforms = workflow_platforms("evidence.yml", extra, &runners).expect("platforms");
        assert!(
            platforms.contains(&"macos_arm64".to_owned()),
            "{platforms:?}"
        );
    }

    #[test]
    fn skips_jobs_that_run_no_bazel() {
        let runners = hosts();
        let extra = "jobs:\n  finish:\n    runs-on: ubuntu-slim\n";
        assert_eq!(
            workflow_platforms("evidence.yml", extra, &runners).expect("platforms"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn rejects_an_unknown_runner() {
        let runners = hosts();
        let extra = "jobs:\n  apple:\n    runs-on: macos-26\n";
        let error = workflow_platforms("evidence.yml", extra, &runners).expect_err("unknown");
        assert!(error.to_string().contains("macos-26"), "{error}");
    }

    #[test]
    fn reads_tag_selected_jobs() {
        let runners = hosts();
        let text = "jobs:\n  hermetic:\n    runs-on: ubuntu-latest\n    steps:\n      - run: |\n          bazel query 'attr(tags, hermetic-consumer, //...) except x'\n";
        let jobs = tag_job_platforms("ci.yml", text, &runners).expect("jobs");
        assert_eq!(jobs["hermetic-consumer"], ["linux_x86_64"]);
    }

    #[test]
    fn ignores_tag_patterns_after_except() {
        let runners = hosts();
        let text = "jobs:\n  j:\n    runs-on: ubuntu-latest\n    steps:\n      - run: bazel query \"set(//...) except attr(tags, '\\bmanual\\b', set(//...))\"\n";
        let jobs = tag_job_platforms("ci.yml", text, &runners).expect("jobs");
        assert!(jobs.is_empty(), "{jobs:?}");
    }

    #[test]
    fn reads_matrix_tag_jobs() {
        let runners = hosts();
        let text = "jobs:\n  c:\n    runs-on: ${{ matrix.runner }}\n    strategy:\n      matrix:\n        include:\n          - runner: ubuntu-latest\n          - runner: macos-15\n    steps:\n      - run: bazel query 'attr(tags, t_1, //...)'\n";
        let jobs = tag_job_platforms("ci.yml", text, &runners).expect("jobs");
        assert_eq!(jobs["t_1"], ["linux_x86_64", "macos_arm64"]);
    }

    #[test]
    fn reads_sharded_matrix_tag_jobs() {
        let runners = hosts();
        let text = "jobs:\n  c:\n    runs-on: ${{ matrix.runner }}\n    strategy:\n      matrix:\n        platform: [linux_x86_64, macos_arm64]\n        shard: [0, 1]\n        include:\n          - platform: linux_x86_64\n            runner: ubuntu-latest\n          - platform: macos_arm64\n            runner: macos-15\n    steps:\n      - run: bazel query 'attr(tags, t_1, //...)'\n";
        let jobs = tag_job_platforms("ci.yml", text, &runners).expect("jobs");
        assert_eq!(jobs["t_1"], ["linux_x86_64", "macos_arm64"]);
        let missing = text.replace(
            "platform: [linux_x86_64, macos_arm64]",
            "platform: [linux_x86_64, macos_arm64, windows_x86_64]",
        );
        let _unused1 = tag_job_platforms("ci.yml", &missing, &runners).unwrap_err();
    }

    #[test]
    fn rejects_matrix_exclude_in_tag_jobs() {
        let runners = hosts();
        let text = "jobs:\n  c:\n    runs-on: ${{ matrix.runner }}\n    strategy:\n      matrix:\n        shard: [0]\n        include:\n          - runner: ubuntu-latest\n        exclude:\n          - shard: 0\n    steps:\n      - run: bazel query 'attr(tags, t_1, //...)'\n";
        let error = tag_job_platforms("ci.yml", text, &runners).expect_err("exclude");
        assert!(
            matches!(error.problem, Problem::MatrixExclude { .. }),
            "{error}"
        );
        assert_eq!(error.path, "ci.yml");
    }

    #[test]
    fn rejects_unknown_runner_and_regex_tags() {
        let runners = hosts();
        let bad_runner =
            "jobs:\n  j:\n    runs-on: macos-26\n    steps:\n      - run: attr(tags, t, //...)\n";
        let _unused1 = tag_job_platforms("ci.yml", bad_runner, &runners).unwrap_err();
        let regex = "jobs:\n  j:\n    runs-on: ubuntu-latest\n    steps:\n      - run: attr(tags, a.b, //...)\n";
        let _unused2 = tag_job_platforms("ci.yml", regex, &runners).unwrap_err();
    }
}
