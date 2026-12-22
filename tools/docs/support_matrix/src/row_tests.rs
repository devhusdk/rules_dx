extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::time::Duration;
use std::env;
use std::path::Path;
use std::process::{Command, ExitCode};
use support_matrix as _;
use yaml_serde as _;

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_process_core::capture::{RunError, run_captured};
use serde_json::Value;

const DIR: &str = "tools/docs/support_matrix";
const USAGE: &str = "usage: row_tests <bazel> <platform> [bazel flags]";
const BAZEL_TIMEOUT: Duration = Duration::from_mins(30);

#[derive(Debug, thiserror::Error)]
enum RowTestsError {
    #[error("bazel {verb} failed: {stderr}")]
    Bazel { verb: String, stderr: String },
    #[error("no rule in {line}")]
    NoRule { line: String },
    #[error("run with bazel run so BUILD_WORKSPACE_DIRECTORY is set")]
    NoWorkspace,
    #[error("bad query line {line}: {source}")]
    QueryLine {
        line: String,
        source: serde_json::Error,
    },
    #[error("serialize {path}: {source}")]
    Serialize {
        path: String,
        source: serde_json::Error,
    },
    #[error("run {program}: {source}")]
    Spawn { program: String, source: RunError },
    #[error("{USAGE}")]
    Usage,
    #[error(transparent)]
    Write(PathIoError),
}

fn bazel(
    program: &str,
    workspace: &Path,
    verb: &str,
    rest: &[&str],
    flags: &[String],
) -> Result<String, RowTestsError> {
    let done = run_captured(
        Command::new(program)
            .current_dir(workspace)
            .arg(verb)
            .args(flags)
            .args(rest),
        BAZEL_TIMEOUT,
    )
    .map_err(|source| RowTestsError::Spawn {
        program: program.to_owned(),
        source,
    })?;
    if !done.success() {
        return Err(RowTestsError::Bazel {
            verb: verb.to_owned(),
            stderr: String::from_utf8_lossy(&done.stderr).into_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&done.stdout).into_owned())
}

fn rules(text: &str) -> Result<Vec<Value>, RowTestsError> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let value: Value =
                serde_json::from_str(line).map_err(|source| RowTestsError::QueryLine {
                    line: line.to_owned(),
                    source,
                })?;
            value
                .get("rule")
                .cloned()
                .ok_or_else(|| RowTestsError::NoRule {
                    line: line.to_owned(),
                })
        })
        .collect()
}

fn attribute<'input>(rule: &'input Value, name: &str) -> Option<&'input Value> {
    rule.get("attribute")?
        .as_array()?
        .iter()
        .find(|attribute| attribute.get("name").and_then(Value::as_str) == Some(name))
}

fn strings(rule: &Value, name: &str) -> Vec<String> {
    attribute(rule, name)
        .and_then(|attribute| attribute.get("stringListValue"))
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn label_of(rule: &Value) -> String {
    rule.get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn macro_target(rule: &Value) -> String {
    let label = label_of(rule);
    let generator = attribute(rule, "generator_name")
        .and_then(|attribute| attribute.get("stringValue"))
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty());
    match (generator, label.rsplit_once(':')) {
        (Some(name), Some((package, _))) => format!("{package}:{name}"),
        _ => label,
    }
}

fn labels_by_row(rules: &[Value], prefix: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut macros: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for rule in rules {
        for tag in strings(rule, "tags") {
            if let Some(row) = tag.strip_prefix(prefix) {
                let _previous = macros
                    .entry(row.to_owned())
                    .or_default()
                    .insert(label_of(rule), macro_target(rule));
            }
        }
    }
    macros
        .into_iter()
        .map(|(row, targets)| {
            let is_helper =
                |label: &str, owner: &str| label != owner && targets.contains_key(owner);
            let labels = targets
                .iter()
                .filter(|(label, owner)| !is_helper(label, owner))
                .map(|(label, _)| label.clone())
                .collect();
            (row, labels)
        })
        .collect()
}

fn write_json(
    workspace: &Path,
    path: &str,
    value: &impl serde::Serialize,
) -> Result<(), RowTestsError> {
    let mut text =
        serde_json::to_string_pretty(value).map_err(|source| RowTestsError::Serialize {
            path: path.to_owned(),
            source,
        })?;
    text.push('\n');
    path_io::write_scratch(&workspace.join(path), text.as_bytes()).map_err(RowTestsError::Write)
}

fn run() -> Result<(), RowTestsError> {
    let mut args = env::args().skip(1);
    let program = args.next().ok_or(RowTestsError::Usage)?;
    let platform = args.next().ok_or(RowTestsError::Usage)?;
    let flags: Vec<String> = args.collect();
    let workspace_dir =
        env::var_os("BUILD_WORKSPACE_DIRECTORY").ok_or(RowTestsError::NoWorkspace)?;
    let workspace = Path::new(&workspace_dir);
    let tagged = rules(&bazel(
        &program,
        workspace,
        "query",
        &["attr(tags, \"row:\", //...)", "--output=streamed_jsonproto"],
        &flags,
    )?)?;
    let mut all = BTreeSet::new();
    for (prefix, file) in [
        ("row:", "row_labels.json"),
        ("consumer-row:", "consumer_labels.json"),
    ] {
        let by_row = labels_by_row(&tagged, prefix);
        all.extend(by_row.values().flatten().cloned());
        write_json(workspace, &format!("{DIR}/{file}"), &by_row)?;
    }
    let query = format!("set({})", all.into_iter().collect::<Vec<_>>().join(" "));
    let expr = format!(
        "str(target.label).removeprefix('@@') if 'IncompatiblePlatformProvider' not in providers(target) and [str(p).removeprefix('@@') for p in build_options(target)['//command_line_option:platforms']] == ['//tools/platforms:{platform}'] else ''"
    );
    let platforms = format!("--platforms=//tools/platforms:{platform}");
    let starlark = format!("--starlark:expr={expr}");
    let compatible_text = bazel(
        &program,
        workspace,
        "cquery",
        &[&platforms, &query, "--output=starlark", &starlark],
        &flags,
    )?;
    let compatible: Vec<&str> = compatible_text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let mut tests: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if !compatible.is_empty() {
        let compatible_query = format!("set({})", compatible.join(" "));
        let found = rules(&bazel(
            &program,
            workspace,
            "query",
            &[&compatible_query, "--output=streamed_jsonproto"],
            &flags,
        )?)?;
        for rule in &found {
            let tags = strings(rule, "tags")
                .into_iter()
                .filter(|tag| !tag.starts_with("row:") && !tag.starts_with("consumer-row:"));
            tests.entry(label_of(rule)).or_default().extend(tags);
        }
    }
    write_json(
        workspace,
        &format!("{DIR}/row_tests/{platform}.json"),
        &tests,
    )
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
