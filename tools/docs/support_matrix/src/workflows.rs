use std::collections::BTreeMap;

use serde_json::Value;

pub const HOSTS_TABLE: &str = "tools/ci/input_validation/hosts.txt";

#[derive(Debug, thiserror::Error)]
#[error("{path}: {problem}")]
pub struct WorkflowError {
    pub path: String,
    #[source]
    pub problem: Problem,
}

#[derive(Debug, thiserror::Error)]
pub enum Problem {
    #[error("host line {0:?} is not `platform runner`")]
    HostLine(String),
    #[error("{0} is not a list")]
    NotList(&'static str),
    #[error("not valid workflow YAML: {0}")]
    Yaml(#[source] yaml_serde::Error),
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

#[inline]
pub fn ci_platforms(path: &str, text: &str) -> Result<Vec<String>, WorkflowError> {
    let document = document(path, text)?;
    let mut listed = document
        .get("on")
        .unwrap_or_else(|| field(&document, "true"));
    for key in ["workflow_dispatch", "inputs", "platform", "options"] {
        listed = field(listed, key);
    }
    let not_list = || {
        error(
            path,
            Problem::NotList("on.workflow_dispatch.inputs.platform.options"),
        )
    };
    listed
        .as_array()
        .ok_or_else(not_list)?
        .iter()
        .map(|value| value.as_str().map(str::to_owned).ok_or_else(not_list))
        .collect()
}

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

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTS: &str = "linux_x86_64 ubuntu-latest\nmacos_arm64 macos-15\n";

    const CI: &str = "
on:
  workflow_dispatch:
    inputs:
      platform:
        type: choice
        options: [linux_x86_64, macos_arm64]
";

    fn hosts() -> BTreeMap<String, String> {
        runner_platforms(HOSTS_TABLE, HOSTS).expect("runners")
    }

    #[test]
    fn reads_the_platforms_the_ci_workflow_can_be_started_on() {
        let platforms = ci_platforms("ci.yml", CI).expect("platforms");
        assert_eq!(platforms, ["linux_x86_64", "macos_arm64"]);
    }

    #[test]
    fn rejects_a_ci_workflow_without_a_platform_choice() {
        for broken in [
            CI.replace("options:", "default:"),
            CI.replace("[linux_x86_64, macos_arm64]", "[1]"),
        ] {
            let error = ci_platforms("ci.yml", &broken).expect_err("no choice");
            assert!(matches!(error.problem, Problem::NotList(_)), "{error}");
        }
    }

    #[test]
    fn reads_the_runner_map() {
        assert_eq!(hosts()["macos-15"], "macos_arm64");
        let error = runner_platforms(HOSTS_TABLE, "macos_arm64\n").expect_err("no runner");
        assert!(matches!(error.problem, Problem::HostLine(_)), "{error}");
    }
}
