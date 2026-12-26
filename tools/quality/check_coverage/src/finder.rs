use alloc::collections::BTreeMap;
use core::time::Duration;
use std::io;
use std::path::Path;
use std::process::Command;

use dx_plan::plan::quality::QUALITY_COMMANDS;
use dx_plan::resolve::{Checks, QueryResult, QueryRunner, ResolvedScope, ScopedSources};
use dx_process::Scope;
use dx_process_core::capture;

const QUERY_TIMEOUT: Duration = Duration::from_secs(3600);

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct CheckTargets {
    pub manual: BTreeMap<String, String>,
    pub usual: BTreeMap<String, String>,
}

pub(crate) struct Bazel;

impl QueryRunner for Bazel {
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let (program, options) = argv
            .split_first()
            .ok_or_else(|| io::Error::other("the query has no command"))?;
        let ran = capture::run_captured(
            Command::new(program).args(options).current_dir(cwd),
            QUERY_TIMEOUT,
        )
        .map_err(io::Error::other)?;
        Ok(QueryResult {
            code: ran.code,
            stderr: ran.stderr,
            stdout: ran.stdout,
        })
    }
}

pub(crate) fn resolved(targets: &[String]) -> ResolvedScope {
    ResolvedScope {
        excluded: Vec::new(),
        kept: Vec::new(),
        scope: Scope::Labels(targets.to_vec()),
        targets: targets.to_vec(),
    }
}

pub(crate) fn check_targets(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
) -> Result<CheckTargets, String> {
    let checks = ScopedSources::default()
        .widen(scopes, workspace, runner, &[])
        .map_err(|error| format!("cannot find the check targets: {error}"))?
        .checks;
    let (usual, manual_owners) = select(&checks, scopes)?;
    let (manual, _) = select(&checks, &manual_owners)?;
    Ok(CheckTargets { manual, usual })
}

fn select(
    checks: &Checks,
    targets: &[String],
) -> Result<(BTreeMap<String, String>, Vec<String>), String> {
    let scope = resolved(targets);
    let mut owners = BTreeMap::new();
    let mut manual = Vec::new();
    for command in QUALITY_COMMANDS {
        let selected = checks
            .select(&scope, &[], command)
            .map_err(|error| error.to_string())?;
        if let Some(owner) = selected.unsure.first() {
            return Err(format!(
                "cannot find the {} check of {owner}, because its package has errors",
                command.name()
            ));
        }
        owners.extend(selected.owners);
        manual.extend(selected.manual);
    }
    Ok((owners, manual))
}

#[cfg(test)]
mod tests {
    use super::{CheckTargets, check_targets};
    use dx_plan::resolve::{QueryResult, QueryRunner};
    use serde_json::{Value, json};
    use std::io;
    use std::path::Path;

    struct Answer {
        code: i32,
        rules: Vec<Value>,
    }

    impl QueryRunner for Answer {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            let lines: Vec<String> = self.rules.iter().map(Value::to_string).collect();
            Ok(QueryResult {
                code: Some(self.code),
                stderr: Vec::new(),
                stdout: lines.join("\n").into_bytes(),
            })
        }
    }

    fn rule(name: &str, tags: &[&str], links: Option<(&str, &str)>) -> Value {
        let mut attributes =
            vec![json!({"name": "tags", "type": "STRING_LIST", "stringListValue": tags})];
        if let Some((owner, target)) = links {
            attributes.push(json!({"name": "owner", "type": "STRING", "stringValue": owner}));
            attributes.push(json!({"name": "target", "type": "LABEL", "stringValue": target}));
        }
        json!({"type": "RULE", "rule": {"name": name, "ruleClass": "some_rule", "attribute": attributes}})
    }

    fn find(code: i32, rules: Vec<Value>) -> Result<CheckTargets, String> {
        let dir = dx_test_scratch::tempdir("check_coverage");
        check_targets(&["//...".to_owned()], dir.path(), &Answer { code, rules })
    }

    fn owned(name: &str, tags: &[&str]) -> Vec<Value> {
        let all = |own: &[&'static str]| [own, tags].concat();
        let owner = name.rsplit(':').next().expect("name");
        let mut rules = vec![rule(name, &all(&["dx-has-checks", "no-lint"]), None)];
        for (kind, tag) in [("format", "dx-format"), ("typecheck", "dx-typecheck")] {
            rules.push(rule(
                &format!("{name}_{kind}"),
                &all(&["dx-check", "manual", tag]),
                Some((owner, &format!("{name}_upstream"))),
            ));
        }
        rules
    }

    #[test]
    fn check_targets_are_found_with_their_owners() {
        let rules = [
            owned("//a:lib", &[]),
            owned("//a:fixture", &["manual", "dx-manual-owner"]),
        ]
        .concat();
        let pairs = |owner: &str| {
            ["format", "typecheck"]
                .map(|kind| (format!("{owner}_{kind}"), owner.to_owned()))
                .into()
        };
        assert_eq!(
            find(0, rules),
            Ok(CheckTargets {
                manual: pairs("//a:fixture"),
                usual: pairs("//a:lib"),
            })
        );
    }

    #[test]
    fn an_owner_whose_checks_are_not_found_is_an_error() {
        let owner = || vec![rule("//a:lib", &["dx-has-checks"], None)];
        for code in [0, 3] {
            let found = find(code, owner());
            assert!(
                found.as_ref().is_err_and(|error| error.contains("//a:lib")),
                "{code}: {found:?}"
            );
        }
    }
}
