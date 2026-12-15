use std::path::Path;

use alloc::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::baseline::Baseline;
use super::scope::{push_widened, rdeps_scope};
use super::seed_repos::owner;
use super::types::WidenedScope;
use super::users::Users;
use crate::resolve::module_inputs::registered_repo;
use crate::resolve::query::{quote_label, quote_set, run_partial_label_query_file};
use crate::resolve::{QueryFailure, QueryRunner, ResolveError, RuleGraph};

const TOOLCHAIN_FLAGS: [&str; 6] = [
    "--output=streamed_jsonproto",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
    "--proto:output_rule_attrs=toolchain,toolchain_type",
    "--",
];

#[derive(Debug)]
struct ChangedToolchain {
    label: String,
    toolchain_type: String,
}

struct ToolchainRule {
    implementation: Option<String>,
    label: String,
    toolchain_type: String,
}

fn external_toolchain_patterns(registrations: &[String]) -> Vec<String> {
    let mut patterns: Vec<String> = registrations
        .iter()
        .filter(|call| call.starts_with("register_toolchains"))
        .flat_map(|call| call.split(['"', '\'']))
        .filter(|piece| registered_repo(piece).is_some())
        .map(str::to_owned)
        .collect();
    patterns.sort();
    patterns.dedup();
    patterns
}

fn toolchain_rules(
    patterns: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<ToolchainRule>, ResolveError> {
    let quoted: Vec<String> = patterns
        .iter()
        .map(|pattern| quote_label(pattern))
        .collect();
    let expression = format!("kind(toolchain, {})", quoted.join(" + "));
    let mut argv =
        dx_process::settingless_argv(dx_process::SettinglessVerb::Query, startup_options);
    argv.extend(TOOLCHAIN_FLAGS.map(str::to_owned));
    argv.push(expression.clone());
    let result = ResolveError::run(runner, &argv, workspace, &expression)?;
    let mut rules = Vec::new();
    for line in String::from_utf8_lossy(&result.stdout).lines() {
        let record: Value = serde_json::from_str(line).map_err(|error| {
            ResolveError::query(
                &expression,
                QueryFailure::Output {
                    detail: format!("toolchain query output: {error}"),
                },
            )
        })?;
        let Some(rule) = record.get("rule") else {
            continue;
        };
        let attribute = |name: &str| {
            rule.get("attribute")?
                .as_array()?
                .iter()
                .find(|attr| attr.get("name").and_then(Value::as_str) == Some(name))?
                .get("stringValue")?
                .as_str()
        };
        if let (Some(label), Some(toolchain_type)) = (
            rule.get("name").and_then(Value::as_str),
            attribute("toolchain_type"),
        ) {
            rules.push(ToolchainRule {
                implementation: attribute("toolchain").map(str::to_owned),
                label: label.to_owned(),
                toolchain_type: toolchain_type.to_owned(),
            });
        }
    }
    Ok(rules)
}

fn changed_toolchains(
    repos: &BTreeSet<String>,
    base: &Baseline,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<ChangedToolchain>, ResolveError> {
    let patterns = external_toolchain_patterns(&base.module.registrations);
    if patterns.is_empty() || repos.is_empty() {
        return Ok(Vec::new());
    }
    let tainted = tainted(repos, base.module.repos.origins());
    let known = base.module.repos.map();
    let mut changed = Vec::new();
    for rule in toolchain_rules(&patterns, workspace, runner, startup_options)? {
        let home = repo_of(&rule.label, None, &base.module.mapping, known);
        let implementation = rule.implementation.as_deref().map_or_else(
            || home.clone(),
            |target| repo_of(target, home.as_deref(), &base.module.mapping, known),
        );
        if [home, implementation]
            .iter()
            .any(|repo| repo.as_deref().is_none_or(|repo| touches(repo, &tainted)))
        {
            changed.push(ChangedToolchain {
                label: rule.label,
                toolchain_type: rule.toolchain_type,
            });
        }
    }
    Ok(changed)
}

// In-repo toolchains among the users of the changed types are noted on
// `users`, so the later reached-toolchain pass also selects the users of
// their types: a toolchain whose implementation needs a changed toolchain
// type is itself changed.
pub(super) fn widen_toolchain_users(
    repos: &BTreeSet<String>,
    base: &Baseline,
    users: &Users<'_>,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    widened: &mut Vec<WidenedScope>,
    targets: &mut Vec<String>,
) {
    let resolved =
        changed_toolchains(repos, base, workspace, runner, startup_options).and_then(|changed| {
            let types: Vec<String> = changed
                .iter()
                .map(|toolchain| toolchain.toolchain_type.clone())
                .collect::<BTreeSet<String>>()
                .into_iter()
                .collect();
            if types.is_empty() {
                return Ok(None);
            }
            let found = toolchain_users(&types, workspace, runner, startup_options)?;
            Ok(Some((changed, types, found)))
        });
    match resolved {
        Ok(None) => {}
        Ok(Some((changed, types, found))) => {
            let first = changed
                .first()
                .map_or("", |toolchain| toolchain.label.as_str());
            let reason = match changed.len() {
                1 => format!("changed external repos reach toolchain {first}"),
                count => format!(
                    "changed external repos reach toolchain {first} and {} more",
                    count.saturating_sub(1)
                ),
            };
            users.widen_toolchain(&found, &format!("users of {}", types.join(", ")));
            targets.extend(found);
            widened.push(WidenedScope {
                scope: rdeps_scope(&types),
                reason,
                repos: types,
            });
        }
        Err(error) => push_widened(
            widened,
            "//...".to_owned(),
            format!("cannot list the users of changed toolchains: {error}"),
        ),
    }
}

pub(super) fn widen_reached_toolchains(
    reached: BTreeMap<String, String>,
    graph: &RuleGraph,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    widened: &mut Vec<WidenedScope>,
    targets: &mut Vec<String>,
) {
    let mut seen: BTreeSet<String> = reached.keys().cloned().collect();
    let mut known_types: BTreeSet<String> = BTreeSet::new();
    let mut pending = reached;
    while let Some((first, what)) = pending.first_key_value() {
        let reason = match pending.len() {
            1 => format!("{what} reach toolchain {first}"),
            count => format!(
                "{what} reach toolchain {first} and {} more",
                count.saturating_sub(1)
            ),
        };
        let labels: Vec<String> = pending.keys().cloned().collect();
        let found =
            toolchain_rules(&labels, workspace, runner, startup_options).and_then(|rules| {
                let types: Vec<String> = rules
                    .into_iter()
                    .map(|rule| rule.toolchain_type)
                    .filter(|toolchain_type| known_types.insert(toolchain_type.clone()))
                    .collect::<BTreeSet<String>>()
                    .into_iter()
                    .collect();
                if types.is_empty() {
                    return Ok((types, Vec::new()));
                }
                let users = toolchain_users(&types, workspace, runner, startup_options)?;
                Ok((types, users))
            });
        let (types, users) = match found {
            Ok(found) => found,
            Err(error) => {
                push_widened(
                    widened,
                    "//...".to_owned(),
                    format!("{reason}, but its users cannot be listed: {error}"),
                );
                return;
            }
        };
        pending = graph
            .reached_rules_of_kind(&users, |kind| kind == "toolchain")
            .into_iter()
            .filter(|label| seen.insert(label.clone()))
            .map(|label| (label, format!("users of {}", types.join(", "))))
            .collect();
        if !types.is_empty() {
            targets.extend(users);
            widened.push(WidenedScope {
                scope: rdeps_scope(&types),
                reason,
                repos: types,
            });
        }
    }
}

// A `toolchain` may name its type through an `alias`, while toolchain
// resolution matches on the actual `toolchain_type`, so rules that require
// the actual type or another alias of it use the toolchain too. The users
// are the reverse dependencies of the named types and of every
// `toolchain_type` they resolve to.
fn toolchain_users(
    types: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let named = format!("set({})", quote_set(types));
    let expression = format!(
        "kind(rule, rdeps(//..., {named} + kind(\"^toolchain_type rule$\", deps({named})))) intersect //..."
    );
    run_partial_label_query_file(
        &expression,
        "users of changed toolchains",
        workspace,
        runner,
        startup_options,
    )
}

fn tainted(repos: &BTreeSet<String>, origins: &BTreeMap<String, String>) -> BTreeSet<String> {
    let mut tainted = repos.clone();
    loop {
        let before = tainted.len();
        let reached: Vec<String> = origins
            .iter()
            .filter(|(_, origin)| tainted.contains(*origin))
            .map(|(repo, _)| repo.clone())
            .collect();
        tainted.extend(reached);
        if tainted.len() == before {
            return tainted;
        }
    }
}

fn touches(repo: &str, tainted: &BTreeSet<String>) -> bool {
    if repo.is_empty() {
        return false;
    }
    if tainted.contains(repo) {
        return true;
    }
    match owner(repo) {
        (module, Some(extension)) => {
            tainted.contains(&module)
                || tainted
                    .iter()
                    .any(|other| owner(other) == (module.clone(), Some(extension)))
        }
        (_, None) => false,
    }
}

fn repo_of(
    label: &str,
    home: Option<&str>,
    mapping: &BTreeMap<String, String>,
    known: &BTreeMap<String, String>,
) -> Option<String> {
    if let Some(rest) = label.strip_prefix("@@") {
        return Some(
            rest.split_once("//")
                .map_or(rest, |(repo, _)| repo)
                .to_owned(),
        );
    }
    let Some(rest) = label.strip_prefix('@') else {
        return Some(home.unwrap_or_default().to_owned());
    };
    let apparent = rest.split_once("//").map_or(rest, |(repo, _)| repo);
    let sibling = home.and_then(|home| match owner(home) {
        (module, Some(extension)) => Some(format!("{module}+{extension}+{apparent}")),
        (_, None) => None,
    });
    sibling
        .filter(|repo| known.contains_key(repo))
        .or_else(|| mapping.get(apparent).cloned())
        .or_else(|| Some(format!("{apparent}+")).filter(|repo| known.contains_key(repo)))
}
