use super::baseline::Baseline;
use super::types::AffectedSelection;
use super::workspace_inputs::ModuleInputCache;
use crate::resolve::{FakeQuery, QueryResult, QueryRunner, ResolveError};
use alloc::collections::BTreeSet;
use dx_adopt::dependency_sets::Ecosystem;
use std::path::Path;

pub(super) const ROOT_BUILD: &str = "package(default_visibility = [\"//visibility:public\"])\n\
filegroup(name = \"a\", srcs = [\"a.txt\"])\n\
filegroup(name = \"b\", srcs = [\"b.txt\"])\n";

pub(super) fn manifest_of(ecosystem: Ecosystem) -> &'static str {
    ecosystem.manifest_name()
}

pub(super) fn graph(rules: &[(&str, &[&str])]) -> QueryResult {
    let lines: Vec<String> = rules
        .iter()
        .map(|entry| {
            let (name, inputs) = (&entry.0, &entry.1);
            serde_json::json!({"type": "RULE", "rule": {"name": name, "ruleInput": inputs}})
                .to_string()
        })
        .collect();
    FakeQuery::ok(&lines.join("\n"))
}

pub(super) fn graph_with_kinds(rules: &[(&str, &str, &[&str])]) -> QueryResult {
    let lines: Vec<String> = rules
        .iter()
        .map(|entry| { let (name, class, inputs) = (&entry.0, &entry.1, &entry.2);
            serde_json::json!({"type": "RULE", "rule": {"name": name, "ruleClass": class, "ruleInput": inputs}})
                .to_string()
        })
        .collect();
    FakeQuery::ok(&lines.join("\n"))
}

pub(super) fn change(path: &str, kind: dx_adopt::ChangeKind) -> dx_adopt::GitChange {
    dx_adopt::GitChange {
        path: path.to_owned(),
        from: None,
        kind,
    }
}

pub(super) fn renamed(from: &str, path: &str) -> dx_adopt::GitChange {
    dx_adopt::GitChange {
        path: path.to_owned(),
        from: Some(from.to_owned()),
        kind: dx_adopt::ChangeKind::Renamed,
    }
}

/// `resolve_affected` with the module inputs read afresh: tests rewrite
/// their workspace between calls, so none shares one run's inputs.
pub(super) fn resolve_affected(
    changes: &[dx_adopt::GitChange],
    repos: &BTreeSet<String>,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    aspect_labels: &[String],
    base: Option<&Baseline>,
) -> Result<AffectedSelection, ResolveError> {
    super::affected::resolve_affected(
        changes,
        repos,
        workspace,
        runner,
        startup_options,
        aspect_labels,
        base,
        &ModuleInputCache::new(workspace),
    )
}
