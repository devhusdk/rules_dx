#![expect(
    clippy::disallowed_methods,
    reason = "runs the bazel of `bazel run` on its own workspace"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, ExitCode};

fn env_words(var: &str) -> Result<Vec<String>, String> {
    let text = std::env::var(var).map_err(|error| format!("{var}: {error}"))?;
    let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
    if words.is_empty() {
        return Err(format!("{var} is empty"));
    }
    Ok(words)
}

fn labels(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect()
}

fn run_bazel(bazel: &str, workspace: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(bazel)
        .args(args)
        .current_dir(workspace)
        .output()
        .map_err(|error| format!("{bazel}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`bazel {}` exited with {}:\n{}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn reached(output: &str, foreign: &BTreeSet<String>) -> BTreeMap<String, Vec<String>> {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for label in labels(output) {
        let Some(repo) = label
            .strip_prefix("@@")
            .and_then(|rest| rest.split("//").next())
        else {
            continue;
        };
        if foreign.contains(repo) {
            found
                .entry(repo.to_owned())
                .or_default()
                .push(label.to_owned());
        }
    }
    found
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let bazel = match (args.next().as_deref(), args.next()) {
        (Some("--bazel"), Some(bazel)) => bazel,
        _ => return Err("usage: foreign_repos_check --bazel <bazel>".to_owned()),
    };
    let workspace = std::env::var("BUILD_WORKSPACE_DIRECTORY")
        .map_err(|error| format!("BUILD_WORKSPACE_DIRECTORY: {error}; run with `bazel run`"))?;
    let patterns = env_words("DX_FOREIGN_PATTERNS")?;
    let foreign: BTreeSet<String> = env_words("DX_FOREIGN_REPOS")?.into_iter().collect();
    let universe = patterns.join(" + ");
    let manual = format!("({universe}) - attr(tags, '\\bmanual\\b', {universe})");
    let targets = run_bazel(&bazel, &workspace, &["query", "--output=label", &manual])?;
    let closure = format!("deps(set({}))", labels(&targets).join(" "));
    let output = run_bazel(
        &bazel,
        &workspace,
        &["cquery", "--consistent_labels", "--output=label", &closure],
    )?;
    let found = reached(&output, &foreign);
    if found.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = found
        .iter()
        .map(|(repo, labels)| format!("  @@{repo}: {}", labels.join(" ")))
        .collect();
    Err(format!(
        "analysing {} for this host reaches repos of other platforms; give the targets that reference them a target_compatible_with for their platform:\n{}",
        patterns.join(" "),
        lines.join("\n")
    ))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("foreign_repos_check: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_drop_configurations_and_blank_lines() {
        assert_eq!(labels("//a:x (abc)\n\n@@r//:y\n"), vec!["//a:x", "@@r//:y"]);
    }

    #[test]
    fn only_labels_in_foreign_repos_are_reported() {
        let foreign = BTreeSet::from(["+cc+dx_msvc".to_owned()]);
        let output = "//cc:a (abc)\n@@+cc+dx_msvc//:lib (abc)\n@@+cc+dx_msvc_runtime//:lib (abc)\n@@+cc+dx_msvc//:inc (def)\n";
        let found = reached(output, &foreign);
        assert_eq!(
            found,
            BTreeMap::from([(
                "+cc+dx_msvc".to_owned(),
                vec![
                    "@@+cc+dx_msvc//:lib".to_owned(),
                    "@@+cc+dx_msvc//:inc".to_owned()
                ]
            )])
        );
    }
}
