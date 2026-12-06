use std::path::Path;

use super::classify::normalize_rel;
use super::packages::PackageCache;
use super::query::run_partial_label_query_file;
use super::{QueryRunner, ResolveError, RuleGraph, quote_set};
use core::slice;

const EVERYTHING: &str = "//...";

const SOURCES_LABEL: &str = "scoped sources";

/// Explicit file scopes that a workspace setting is bound to.
#[must_use]
#[inline]
pub fn bound_config_files(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Vec<String> {
    if scopes.iter().any(|scope| scope == EVERYTHING) {
        return Vec::new();
    }
    let mut packages = PackageCache::default();
    let files: Vec<(&String, String)> = scopes
        .iter()
        .filter(|scope| !scope.starts_with("//") && !scope.starts_with('@'))
        .filter_map(|scope| {
            let rel = normalize_rel(scope).ok()?;
            workspace.join(&rel).is_file().then_some((rel, scope))
        })
        .filter_map(|(rel, scope)| {
            let label = packages.file_label(workspace, &rel, scope).ok()?;
            Some((scope, label))
        })
        .collect();
    if files.is_empty() {
        return Vec::new();
    }
    let Ok(flagged) = dx_adopt::bazelrc_flag_targets(workspace) else {
        return Vec::new();
    };
    if flagged.is_empty() {
        return Vec::new();
    }
    let mut graph: Option<RuleGraph> = None;
    let mut bound = Vec::new();
    for (scope, label) in files {
        let is_bound = if flagged.contains(&label) {
            true
        } else {
            if graph.is_none() {
                match RuleGraph::load(workspace, runner, startup_options) {
                    Ok(loaded) => graph = Some(loaded),
                    Err(_) => return Vec::new(),
                }
            }
            graph.as_ref().is_some_and(|loaded| {
                loaded
                    .reached_rules(slice::from_ref(&label))
                    .iter()
                    .any(|rule| flagged.contains(rule))
            })
        };
        if is_bound {
            bound.push(scope.clone());
        }
    }
    bound
}

/// With source labels.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn with_source_labels(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    if scopes.is_empty() || scopes.iter().any(|scope| scope == EVERYTHING) {
        return Ok(scopes.to_vec());
    }
    let expression = format!(
        "let scoped = deps(set({}), 1) in kind('source file', $scoped + deps(kind('^(alias|filegroup|genrule) rule$', $scoped), 1))",
        quote_set(scopes)
    );
    let sources = run_partial_label_query_file(
        &expression,
        SOURCES_LABEL,
        workspace,
        runner,
        startup_options,
    )?;
    let mut widened = scopes.to_vec();
    widened.extend(sources.into_iter().filter(|label| label.starts_with("//")));
    widened.sort();
    widened.dedup();
    Ok(widened)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::{FakeQuery, NeverQuery};
    use dx_test_scratch::write;
    use dx_testing::cli::{graph_rule, strings};

    fn workspace(scratch: &Path) {
        write(scratch, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            scratch,
            ".bazelrc",
            "build --@rules_rust//rust/settings:clippy.toml=//tools/workspace:clippy.toml\nbuild --@rules_dx//:policy=//.dx:policy\n",
        )
        .unwrap();
        write(scratch, "tools/workspace/BUILD.bazel", "").unwrap();
        write(scratch, "tools/workspace/clippy.toml", "").unwrap();
        write(scratch, ".dx/BUILD.bazel", "").unwrap();
        write(scratch, ".dx/ruff.toml", "").unwrap();
        write(scratch, "pkg/BUILD.bazel", "").unwrap();
        write(scratch, "pkg/a.py", "").unwrap();
    }

    #[test]
    fn flagged_file_is_bound_and_scope_is_kept() {
        let scratch = dx_test_scratch::scratch("dx-config-scope-direct-").unwrap();
        let root = scratch.path();
        workspace(root);
        assert_eq!(
            bound_config_files(
                &strings(&["pkg", "tools/workspace/clippy.toml"]),
                root,
                &NeverQuery,
                &[]
            ),
            strings(&["tools/workspace/clippy.toml"])
        );
    }

    #[test]
    fn file_reaching_a_flagged_target_is_bound() {
        let scratch = dx_test_scratch::scratch("dx-config-scope-chain-").unwrap();
        let root = scratch.path();
        workspace(root);
        let query = FakeQuery::new(vec![FakeQuery::graph(&[
            graph_rule("//.dx:ruff", &["//.dx:ruff.toml"], &[]),
            graph_rule("//.dx:policy", &["//.dx:ruff"], &[]),
        ])]);
        assert_eq!(
            bound_config_files(&strings(&[".dx/ruff.toml"]), root, &query, &[]),
            strings(&[".dx/ruff.toml"])
        );
    }

    #[test]
    fn ordinary_file_is_not_bound() {
        let scratch = dx_test_scratch::scratch("dx-config-scope-plain-").unwrap();
        let root = scratch.path();
        workspace(root);
        let query = FakeQuery::new(vec![FakeQuery::graph(&[graph_rule(
            "//pkg:a",
            &["//pkg:a.py"],
            &[],
        )])]);
        assert_eq!(
            bound_config_files(&strings(&["pkg/a.py"]), root, &query, &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn workspace_without_bazelrc_binds_nothing() {
        let scratch = dx_test_scratch::scratch("dx-config-scope-none-").unwrap();
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(root, "pkg/BUILD.bazel", "").unwrap();
        write(root, "pkg/a.py", "").unwrap();
        assert_eq!(
            bound_config_files(&strings(&["pkg/a.py"]), root, &NeverQuery, &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn mixed_scopes_report_only_the_bound_files_in_order() {
        let scratch = dx_test_scratch::scratch("dx-config-scope-mixed-").unwrap();
        let root = scratch.path();
        workspace(root);
        let query = FakeQuery::new(vec![FakeQuery::graph(&[graph_rule(
            "//pkg:a",
            &["//pkg:a.py"],
            &[],
        )])]);
        assert_eq!(
            bound_config_files(
                &strings(&["pkg/a.py", "tools/workspace/clippy.toml", "pkg"]),
                root,
                &query,
                &[]
            ),
            strings(&["tools/workspace/clippy.toml"])
        );
    }

    #[test]
    fn everything_scope_binds_nothing() {
        let scratch = dx_test_scratch::scratch("dx-config-scope-all-").unwrap();
        let root = scratch.path();
        workspace(root);
        assert_eq!(
            bound_config_files(
                &strings(&["//...", "tools/workspace/clippy.toml"]),
                root,
                &NeverQuery,
                &[]
            ),
            Vec::<String>::new()
        );
    }
}
