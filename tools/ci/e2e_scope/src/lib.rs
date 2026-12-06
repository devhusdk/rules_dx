//! Helpers of the CI jobs that a change scopes: whether the consumer e2e job must run, which lint tests the all-hosts clippy job runs, and whether an expected failure or warning happened.

pub mod expect;

use serde_json::Value;

/// What dx reported as affected by a change.
struct Affected {
    changed_files: Vec<Value>,
    targets: Vec<Value>,
    whole_repo: bool,
}

/// Reports whether the e2e job is needed.
///
/// # Errors
///
/// Returns a message when the events are malformed or lack an affected plan.
#[inline]
pub fn needed(events: &str) -> Result<bool, String> {
    let affected = affected(events)?;
    let e2e = affected
        .changed_files
        .iter()
        .any(|file| file.as_str().is_some_and(runs_consumer));
    Ok(affected.whole_repo || !affected.targets.is_empty() || e2e)
}

/// Returns the query for the lint tests to run: every one without events, else those that lint an affected target, or none when no target is affected.
///
/// A lint test sits in the package of the targets it lints and depends on them directly, and dx's affected set already holds every reverse dependency of a change, so the same-package direct rdeps are each lint test whose findings can differ.
/// A universe-wide rdeps would load the closure of `//...`, every select branch included, which fetches the toolchains of every host and fills a runner's disk.
///
/// # Errors
///
/// Returns a message when the events are malformed or lack an affected plan.
#[inline]
pub fn lint_query(events: Option<&str>) -> Result<Option<String>, String> {
    let Some(text) = events else {
        return Ok(Some(lint_tests("//...")));
    };
    let affected = affected(text)?;
    if affected.whole_repo {
        return Ok(Some(lint_tests("//...")));
    }
    let labels = affected
        .targets
        .iter()
        .map(|target| {
            target
                .as_str()
                .map(|label| format!("\"{label}\""))
                .ok_or_else(|| "affected.targets holds a non-string".to_owned())
        })
        .collect::<Result<Vec<String>, String>>()?;
    if labels.is_empty() {
        return Ok(None);
    }
    Ok(Some(lint_tests(&format!(
        "same_pkg_direct_rdeps(set({}))",
        labels.join(" ")
    ))))
}

fn affected(events: &str) -> Result<Affected, String> {
    for line in events.lines().filter(|line| !line.trim().is_empty()) {
        let event: Value =
            serde_json::from_str(line).map_err(|error| format!("not a dx JSON event: {error}"))?;
        if event.get("event").and_then(Value::as_str) != Some("command_started") {
            continue;
        }
        let Some(plan) = event.get("affected") else {
            return Err("command_started has no affected plan; run dx with --affected".to_owned());
        };
        let list = |key: &str| {
            plan.get(key)
                .and_then(Value::as_array)
                .cloned()
                .ok_or_else(|| format!("affected.{key} is not a list"))
        };
        return Ok(Affected {
            changed_files: list("changed_files")?,
            targets: list("targets")?,
            whole_repo: plan
                .get("whole_repo")
                .and_then(Value::as_bool)
                .ok_or("affected.whole_repo is not a boolean")?,
        });
    }
    Err("no command_started event".to_owned())
}

/// The lint tests of every host among the tests of universe, which dx leaves out of its wildcards.
fn lint_tests(universe: &str) -> String {
    format!(
        r#"attr(tags, "\bdx-clippy-lint\b", tests({universe})) except attr(tags, "\bmanual\b", //...)"#
    )
}

fn runs_consumer(path: &str) -> bool {
    path.starts_with("e2e/")
        || path.starts_with(".github/actions/")
        || matches!(
            path,
            ".github/workflows/ci.yml" | "tools/dx" | "tools/dx.cmd"
        )
}
