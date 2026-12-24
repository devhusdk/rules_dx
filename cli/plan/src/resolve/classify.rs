use std::io;
use std::path::{Component, Path};
use std::slice;

use super::packages::PackageCache;
use super::{QueryFailure, QueryRunner, ResolveError, RuleGraph};

#[derive(Clone)]
pub(crate) struct FileScope {
    pub(crate) label: String,
    pub(crate) scope: String,
}

pub(crate) struct ClassifiedScopes {
    pub(crate) files: Vec<FileScope>,
    pub(crate) labels: Vec<String>,
    pub(crate) paths: Vec<String>,
    pub(crate) patterns: Vec<String>,
}

pub(crate) fn normalize_rel(raw: &str) -> Result<String, ResolveError> {
    if raw.is_empty() {
        return Err(ResolveError::EmptyScope);
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return Err(ResolveError::OutsideWorkspace {
            scope: raw.to_owned(),
        });
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ResolveError::OutsideWorkspace {
                    scope: raw.to_owned(),
                });
            }
        }
    }
    Ok(parts.join("/"))
}

fn dir_pattern(rel: &str) -> String {
    if rel.is_empty() {
        "//...".to_owned()
    } else {
        format!("//{rel}/...")
    }
}

#[must_use]
#[inline]
pub fn first_line(bytes: &[u8]) -> String {
    dx_output::first_diagnostic_line(bytes, 300, "no Bazel diagnostic")
}

pub(crate) fn parse_owners(stdout: &[u8], label: &str) -> Result<Vec<String>, ResolveError> {
    use core::str;
    let text = str::from_utf8(stdout).ok().ok_or_else(|| {
        ResolveError::query(
            label,
            QueryFailure::Output {
                detail: "query output is not UTF-8".to_owned(),
            },
        )
    })?;
    let mut owners: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    owners.sort();
    owners.dedup();
    Ok(owners)
}

pub(crate) fn classify_scopes(
    scopes: &[String],
    workspace: &Path,
    cache: &mut PackageCache,
) -> Result<ClassifiedScopes, ResolveError> {
    classify(scopes, workspace, cache, false)
}

pub(crate) fn classify_generate_scopes(
    scopes: &[String],
    workspace: &Path,
) -> Result<Vec<String>, ResolveError> {
    use std::fs;
    let mut targets = Vec::new();
    for raw in scopes {
        if raw.starts_with("//") {
            targets.push(raw.clone());
            continue;
        }
        if raw.starts_with('@') {
            return Err(ResolveError::ExternalScope { scope: raw.clone() });
        }
        if raw.starts_with(':') {
            return Err(ResolveError::RelativeLabel { scope: raw.clone() });
        }
        let rel = normalize_rel(raw)?;
        if rel.chars().any(char::is_control) {
            return Err(ResolveError::UnsupportedName { scope: raw.clone() });
        }
        let metadata = fs::symlink_metadata(workspace.join(&rel))
            .ok()
            .ok_or_else(|| ResolveError::PathNotFound { scope: raw.clone() })?;
        if metadata.is_dir() {
            targets.push(dir_pattern(&rel));
        } else if metadata.is_file() {
            let dir = Path::new(&rel)
                .parent()
                .map(|parent| parent.to_string_lossy().into_owned())
                .unwrap_or_default();
            targets.push(format!("//{dir}:all"));
        } else {
            return Err(ResolveError::NotFileOrDir { scope: raw.clone() });
        }
    }
    targets.sort();
    targets.dedup();
    Ok(targets)
}

pub(crate) fn classify_run_scopes(
    scopes: &[String],
    workspace: &Path,
    cache: &mut PackageCache,
) -> Result<ClassifiedScopes, ResolveError> {
    classify(scopes, workspace, cache, true)
}

fn check_recursive_label_has_packages(raw: &str, workspace: &Path) -> Result<(), ResolveError> {
    let Some(prefix) = raw.strip_suffix("/...") else {
        return Ok(());
    };
    let rel = prefix.trim_start_matches('/');
    if rel.contains(':') || rel.contains("...") {
        return Ok(());
    }
    check_dir_has_packages(raw, rel, workspace)
}

fn check_dir_has_packages(raw: &str, rel: &str, workspace: &Path) -> Result<(), ResolveError> {
    if rel.is_empty() || has_build_file_under(&workspace.join(rel)) {
        Ok(())
    } else {
        Err(ResolveError::NoTargets {
            scope: raw.to_owned(),
            suggestions: suggest_packages(rel, workspace),
        })
    }
}

fn suggest_packages(rel: &str, workspace: &Path) -> Vec<String> {
    use std::fs;
    let mut parent = Path::new(rel.trim_end_matches('/'));
    let mut missing = String::new();
    while !workspace.join(parent).is_dir() {
        missing = parent
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        match parent.parent() {
            Some(up) => parent = up,
            None => return Vec::new(),
        }
    }
    if missing.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(workspace.join(parent)) else {
        return Vec::new();
    };
    let mut ranked = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let dir = entry.path();
        let has_build = dir.join("BUILD").is_file() || dir.join("BUILD.bazel").is_file();
        let distance = edit_distance(&missing, &name);
        if dir.is_dir() && has_build && distance <= 2 {
            ranked.push((distance, name));
        }
    }
    ranked.sort();
    ranked
        .into_iter()
        .take(3)
        .map(|(_, name)| {
            let base = parent.to_string_lossy();
            if base.is_empty() {
                format!("//{name}")
            } else {
                format!("//{base}/{name}")
            }
        })
        .collect()
}

fn edit_distance(source: &str, target: &str) -> usize {
    let b_chars: Vec<char> = target.chars().collect();
    let mut row: Vec<usize> = (0..=b_chars.len()).collect();
    for (i, ca) in source.chars().enumerate() {
        let mut previous = i;
        let mut left = i + 1;
        for (cell, cb) in row.iter_mut().skip(1).zip(&b_chars) {
            let held = *cell;
            left = (previous + usize::from(ca != *cb))
                .min(left + 1)
                .min(held + 1);
            *cell = left;
            previous = held;
        }
        if let Some(first) = row.first_mut() {
            *first = i + 1;
        }
    }
    row.last().copied().unwrap_or_default()
}

fn has_build_file_under(dir: &Path) -> bool {
    use std::fs;
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            subdirs.push(entry.path());
        } else if entry.file_name() == "BUILD" || entry.file_name() == "BUILD.bazel" {
            return true;
        }
    }
    subdirs.iter().any(|sub| has_build_file_under(sub))
}

fn classify(
    scopes: &[String],
    workspace: &Path,
    cache: &mut PackageCache,
    allow_external: bool,
) -> Result<ClassifiedScopes, ResolveError> {
    use std::fs;
    let mut classified = ClassifiedScopes {
        labels: Vec::new(),
        files: Vec::new(),
        patterns: Vec::new(),
        paths: Vec::new(),
    };
    for raw in scopes {
        if raw.starts_with("//") || (allow_external && raw.starts_with('@') && raw.contains("//")) {
            if raw.starts_with("//") {
                check_recursive_label_has_packages(raw, workspace)?;
            }
            classified.labels.push(raw.clone());
            continue;
        }
        if raw.starts_with('@') {
            return Err(ResolveError::ExternalScope { scope: raw.clone() });
        }
        if raw.starts_with(':') {
            return Err(ResolveError::RelativeLabel { scope: raw.clone() });
        }
        let rel = normalize_rel(raw)?;
        if rel.chars().any(char::is_control) {
            return Err(ResolveError::UnsupportedName { scope: raw.clone() });
        }
        let entry = workspace.join(&rel);
        let metadata = fs::symlink_metadata(&entry).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound
                || error.kind() == io::ErrorKind::NotADirectory
            {
                ResolveError::PathNotFound { scope: raw.clone() }
            } else {
                ResolveError::query(
                    &cache
                        .file_label(workspace, &rel, raw)
                        .unwrap_or_else(|_| raw.clone()),
                    QueryFailure::Prepare {
                        detail: error.to_string(),
                    },
                )
            }
        })?;
        if metadata.is_dir() {
            check_dir_has_packages(raw, &rel, workspace)?;
            classified.patterns.push(dir_pattern(&rel));
            classified.paths.push(raw.clone());
        } else if metadata.is_file() {
            let label = cache.file_label(workspace, &rel, raw)?;
            classified.files.push(FileScope {
                scope: raw.clone(),
                label,
            });
            classified.paths.push(raw.clone());
        } else {
            return Err(ResolveError::NotFileOrDir { scope: raw.clone() });
        }
    }
    Ok(classified)
}

fn no_owner_error(files: &[FileScope]) -> ResolveError {
    use std::collections;
    let mut seen = collections::HashSet::new();
    let mut scopes = Vec::new();
    let mut labels = Vec::new();
    for file in files {
        if seen.insert((file.scope.as_str(), file.label.as_str())) {
            scopes.push(file.scope.clone());
            labels.push(file.label.clone());
        }
    }
    ResolveError::NoOwner {
        files: scopes,
        labels,
    }
}

pub(crate) fn files_graph(
    files: &[FileScope],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<(RuleGraph, Vec<String>), ResolveError> {
    let labels: Vec<String> = files.iter().map(|file| file.label.clone()).collect();
    let packages = RuleGraph::load_packages(workspace, runner, startup_options, &labels)?;
    packages.require_loaded(labels.iter().map(String::as_str))?;
    let mut owners = packages.file_owners(&labels);
    let unowned = without_owner(files, &packages);
    if unowned.is_empty() {
        return Ok((packages, owners));
    }
    let main = RuleGraph::load_main(workspace, runner, startup_options)?;
    let missing = without_owner(&unowned, &main);
    if !missing.is_empty() {
        let _complete = main.require_complete()?;
        return Err(no_owner_error(&missing));
    }
    let unowned: Vec<String> = unowned.into_iter().map(|file| file.label).collect();
    owners.extend(main.file_owners(&unowned));
    owners.sort();
    owners.dedup();
    Ok((main, owners))
}

fn without_owner(files: &[FileScope], graph: &RuleGraph) -> Vec<FileScope> {
    files
        .iter()
        .filter(|file| graph.file_owners(slice::from_ref(&file.label)).is_empty())
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::query::quote_label;
    use crate::resolve::resolve;
    use crate::resolve::rule_graph::{packages_expression, query_flags};
    use dx_process::Scope;
    use dx_test_scratch::write;

    use crate::resolve::FakeQuery;
    use crate::resolve::NeverQuery;
    use crate::resolve::QueryResult;
    use crate::resolve::tree;
    use crate::resolve::types::KEEP_GOING_PARTIAL;
    use dx_testing::cli::{graph_rule, graph_rule_with_aspect, graph_stdout, strings};

    fn file_label(workspace: &Path, rel: &str, scope: &str) -> Result<String, ResolveError> {
        PackageCache::default().file_label(workspace, rel, scope)
    }

    #[test]
    fn edit_distance_counts_changed_characters() {
        for (source, target, want) in [
            ("", "", 0),
            ("", "abc", 3),
            ("abc", "", 3),
            ("abc", "abc", 0),
            ("pythn", "python", 1),
            ("kitten", "sitting", 3),
            ("\u{e6}b", "ab", 1),
        ] {
            assert_eq!(edit_distance(source, target), want, "{source} {target}");
        }
    }

    #[test]
    fn a_tree_without_build_files_is_no_targets() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-notargets-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "empty/sub/file.txt", "x").unwrap();
        write(&workspace, "pkg/deep/BUILD.bazel", "").unwrap();
        let query = NeverQuery;
        for scope in ["//empty/...", "empty", "empty/sub"] {
            let err = resolve(&strings(&[scope]), &tree(&workspace), &query, &[]).unwrap_err();
            assert_eq!(
                err,
                ResolveError::NoTargets {
                    scope: scope.to_owned(),
                    suggestions: vec![],
                }
            );
        }
        let missing_err =
            resolve(&strings(&["//missing/..."]), &tree(&workspace), &query, &[]).unwrap_err();
        assert!(
            matches!(missing_err, ResolveError::NoTargets { .. }),
            "{missing_err:?}"
        );
        let ok =
            resolve(&strings(&["//pkg/..."]), &tree(&workspace), &query, &[]).expect("resolve");
        assert_eq!(ok.targets, strings(&["//pkg/..."]));
    }

    #[test]
    fn no_targets_suggests_similar_packages() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-suggest-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "cli/worktree/BUILD.bazel", "").unwrap();
        write(&workspace, "cli/plan/BUILD.bazel", "").unwrap();
        write(&workspace, "cli/notes/file.txt", "x").unwrap();
        let query = NeverQuery;
        let err = resolve(
            &strings(&["//cli/worktre/..."]),
            &tree(&workspace),
            &query,
            &[],
        )
        .unwrap_err();
        assert!(
            err.to_string().ends_with("; did you mean //cli/worktree?"),
            "{err}"
        );
        let far_err = resolve(
            &strings(&["//cli/zzzzzz/..."]),
            &tree(&workspace),
            &query,
            &[],
        )
        .unwrap_err();
        assert!(!far_err.to_string().contains("did you mean"), "{far_err}");
    }

    #[test]
    fn empty_scope_selects_repository() {
        let query = NeverQuery;
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-empty-");
        let workspace = scratch.path().to_path_buf();
        let got = resolve(&[], &tree(&workspace), &query, &[]).expect("resolve");
        assert_eq!(got.scope, Scope::Repository);
        assert_eq!(got.targets, strings(&["//..."]));
    }

    #[test]
    fn label_only_scopes_pass_through_in_order() {
        let query = NeverQuery;
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-labels-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "b/BUILD.bazel", "").unwrap();
        let input = strings(&["//b/...", "//a:one", "@repo//c/..."]);
        let err = resolve(&input, &tree(&workspace), &query, &[]).expect_err("external must fail");
        assert_eq!(
            err,
            ResolveError::ExternalScope {
                scope: "@repo//c/...".to_owned(),
            }
        );
        let plain_input = strings(&["//b/...", "//a:one"]);
        let got = resolve(&plain_input, &tree(&workspace), &query, &[]).expect("resolve");
        assert_eq!(got.scope, Scope::Labels(strings(&["//b/...", "//a:one"])));
        assert_eq!(got.targets, strings(&["//b/...", "//a:one"]));
    }

    #[test]
    fn relative_labels_fail_with_guidance() {
        let query = NeverQuery;
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-relative-");
        let workspace = scratch.path().to_path_buf();
        let err =
            resolve(&strings(&[":corpus"]), &tree(&workspace), &query, &[]).expect_err("relative");
        assert_eq!(
            err,
            ResolveError::RelativeLabel {
                scope: ":corpus".to_owned(),
            }
        );
        assert!(err.to_string().contains("//"));
    }

    #[test]
    fn file_resolves_through_one_rule_graph_query() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-file-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule("//pkg:extra", &["//pkg:a.py"], &[]),
            graph_rule("//pkg:other", &["//pkg:b.py"], &[]),
        ]))]);
        let got =
            resolve(&strings(&["pkg/a.py"]), &tree(&workspace), &query, &[]).expect("resolve");
        assert_eq!(
            got.targets,
            strings(&["//pkg:extra", "//pkg:lib"]),
            "owners are sorted and deduplicated"
        );
        assert_eq!(
            got.scope,
            Scope::ResolvedOwners(strings(&["//pkg:extra", "//pkg:lib"]))
        );
        let calls = query.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, workspace, "query runs in the workspace");
        let mut expected = strings(&["bazel", "--nohome_rc", "--nosystem_rc", "query"]);
        expected.extend(query_flags().iter().cloned());
        expected.push(packages_expression(&strings(&["//pkg:a.py"])));
        assert_eq!(calls[0].0, expected);
    }

    #[test]
    fn a_file_scope_skips_manual_fixtures_that_carry_the_file_only_through_an_aspect() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-file-manual-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "tool/BUILD.bazel", "").unwrap();
        write(&workspace, "tool/driver.escript", "x\n").unwrap();
        write(&workspace, "fixtures/BUILD.bazel", "").unwrap();
        write(&workspace, "fixtures/only_manual.py", "x = 1\n").unwrap();
        let query = || {
            FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
                graph_rule_with_aspect("//lib:compile", &[], &["//tool:driver.escript"], &[]),
                graph_rule_with_aspect(
                    "//fixtures:bad_config_subject",
                    &[],
                    &["//tool:driver.escript"],
                    &["manual"],
                ),
                graph_rule_with_aspect(
                    "//fixtures:opted_in",
                    &[],
                    &["//tool:driver.escript"],
                    &["dx-clippy-all-hosts"],
                ),
                graph_rule(
                    "//fixtures:driver_test",
                    &["//tool:driver.escript"],
                    &["manual"],
                ),
                graph_rule(
                    "//fixtures:negative",
                    &["//fixtures:only_manual.py"],
                    &["manual"],
                ),
            ]))])
        };
        let got = resolve(
            &strings(&["tool/driver.escript"]),
            &tree(&workspace),
            &query(),
            &[],
        )
        .expect("resolve");
        assert_eq!(
            got.targets,
            strings(&[
                "//fixtures:driver_test",
                "//fixtures:opted_in",
                "//lib:compile"
            ]),
            "a manual fixture that only carries the tool through an aspect is not selected"
        );
        let only = resolve(
            &strings(&["fixtures/only_manual.py"]),
            &tree(&workspace),
            &query(),
            &[],
        )
        .expect("resolve");
        assert_eq!(
            only.targets,
            strings(&["//fixtures:negative"]),
            "a file owned by nothing but a manual target still resolves to it"
        );
        let both = resolve(
            &strings(&["tool/driver.escript", "fixtures/only_manual.py"]),
            &tree(&workspace),
            &query(),
            &[],
        )
        .expect("resolve");
        assert_eq!(
            both.targets,
            strings(&[
                "//fixtures:driver_test",
                "//fixtures:negative",
                "//fixtures:opted_in",
                "//lib:compile"
            ]),
            "each file keeps its own owners"
        );
    }

    #[test]
    fn file_argv_quotes_spaces_and_special_characters() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-quoting-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/my file.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[graph_rule(
            "//pkg:lib",
            &["//pkg:my file.py"],
            &[],
        )]))]);
        let got = resolve(
            &strings(&["pkg/my file.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect("resolve");
        assert_eq!(got.targets, strings(&["//pkg:lib"]));
        let calls = query.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0.last(),
            Some(&packages_expression(&strings(&["//pkg:my file.py"])))
        );
        assert_eq!(quote_label("//pkg:a\"b\\c"), "\"//pkg:a\\\"b\\\\c\"");
    }

    #[test]
    fn multiple_files_share_one_rule_graph_query() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-batch-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/b.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule("//pkg:extra", &["//pkg:b.py"], &[]),
        ]))]);
        let got = resolve(
            &strings(&["pkg/b.py", "pkg/a.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect("resolve");
        assert_eq!(got.targets, strings(&["//pkg:extra", "//pkg:lib"]));
        let calls = query.calls();
        assert_eq!(calls.len(), 1, "one rule graph query covers every file");
        assert_eq!(
            calls[0].0.last(),
            Some(&packages_expression(&strings(&[
                "//pkg:a.py",
                "//pkg:b.py"
            ])))
        );
    }

    #[test]
    fn empty_batch_mapping_names_every_file() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-batch-empty-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/b.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok("\n"), FakeQuery::ok("\n")]);
        let err = resolve(
            &strings(&["pkg/a.py", "pkg/b.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect_err("orphans");
        assert_eq!(
            err,
            ResolveError::NoOwner {
                files: strings(&["pkg/a.py", "pkg/b.py"]),
                labels: strings(&["//pkg:a.py", "//pkg:b.py"]),
            }
        );
        assert_eq!(query.calls().len(), 2);
    }

    #[test]
    fn mixed_owned_and_orphan_files_report_every_orphan() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-batch-partial-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/owned.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/orphan.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/my orphan.py", "x = 1\n").unwrap();
        let rules = || {
            FakeQuery::ok(&graph_stdout(&[
                graph_rule("//pkg:lib", &["//pkg:owned.py", "//other:dep"], &[]),
                graph_rule("//other:dep", &["//other:x.py"], &[]),
            ]))
        };
        let query = FakeQuery::new(vec![rules(), rules()]);
        let err = resolve(
            &strings(&["pkg/owned.py", "pkg/orphan.py", "pkg/my orphan.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect_err("partial ownership must fail");
        assert_eq!(
            err,
            ResolveError::NoOwner {
                files: strings(&["pkg/orphan.py", "pkg/my orphan.py"]),
                labels: strings(&["//pkg:orphan.py", "//pkg:my orphan.py"]),
            }
        );
        assert!(err.to_string().contains("pkg/orphan.py"), "{err}");
        assert!(err.to_string().contains("pkg/my orphan.py"), "{err}");
        assert_eq!(query.calls().len(), 2);
    }

    #[test]
    fn a_file_that_only_another_package_uses_has_that_owner() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-other-package-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/exported.json", "{}\n").unwrap();
        let library = graph_rule("//pkg:lib", &["//pkg:a.py"], &[]);
        let packages = FakeQuery::ok(&graph_stdout(slice::from_ref(&library)));
        let main = FakeQuery::ok(&graph_stdout(&[
            library,
            graph_rule("//:exports", &["//pkg:exported.json"], &[]),
        ]));
        let query = FakeQuery::new(vec![packages, main]);
        let got = resolve(
            &strings(&["pkg/a.py", "pkg/exported.json"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect("resolve");
        assert_eq!(got.targets, strings(&["//:exports", "//pkg:lib"]));
    }

    #[test]
    fn a_broken_package_stops_only_the_files_that_need_it() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-broken-package-");
        let workspace = scratch.path().to_path_buf();
        for file in ["a/main.py", "a/orphan.py", "b/main.py"] {
            write(&workspace, file, "x = 1\n").unwrap();
        }
        for package in ["a", "b"] {
            write(&workspace, &format!("{package}/BUILD.bazel"), "").unwrap();
        }
        let root = dx_path::posix(&workspace);
        for error in [
            "error loading package 'b': cannot load '//:gone.bzl'".to_owned(),
            "no such package 'b': Unable to read the BUILD file".to_owned(),
            "package contains errors: b".to_owned(),
            format!("{root}/b/BUILD.bazel:1:5: syntax error at 'newline'"),
        ] {
            let run = |file: &str| {
                let partial = || QueryResult {
                    code: Some(KEEP_GOING_PARTIAL),
                    stderr: format!("ERROR: {error}\n").into_bytes(),
                    ..FakeQuery::graph(&[graph_rule(
                        "//a:lib",
                        &["//a:main.py", "//b:main.py"],
                        &[],
                    )])
                };
                let query = FakeQuery::new(vec![partial(), partial()]);
                resolve(&strings(&[file]), &tree(&workspace), &query, &[])
            };
            let healthy = run("a/main.py").unwrap_or_else(|err| panic!("{error}: {err:?}"));
            assert_eq!(healthy.targets, strings(&["//a:lib"]), "{error}");
            for file in ["b/main.py", "a/orphan.py"] {
                let ResolveError::QueryFailed {
                    failure:
                        QueryFailure::Exit {
                            excerpt: Some(excerpt),
                            ..
                        },
                    ..
                } = run(file).expect_err(&error)
                else {
                    panic!("{file}: want the error of Bazel: {error}");
                };
                assert!(excerpt.text.contains(&error), "{file}: {excerpt:?}");
            }
        }
    }

    #[test]
    fn overlapping_owners_cover_every_file() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-batch-overlap-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/b.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule("//pkg:lib", &["//pkg:a.py", "//pkg:b.py"], &[]),
            graph_rule("//pkg:extra", &["//pkg:a.py"], &[]),
        ]))]);
        let got = resolve(
            &strings(&["pkg/a.py", "pkg/b.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect("resolve");
        assert_eq!(got.targets, strings(&["//pkg:extra", "//pkg:lib"]));
        assert_eq!(query.calls().len(), 1);
    }

    #[test]
    fn duplicate_orphan_scopes_are_listed_once() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-batch-dup-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok("\n"), FakeQuery::ok("\n")]);
        let err = resolve(
            &strings(&["pkg/a.py", "pkg/a.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect_err("orphans");
        assert_eq!(
            err,
            ResolveError::NoOwner {
                files: strings(&["pkg/a.py"]),
                labels: strings(&["//pkg:a.py"]),
            }
        );
        assert_eq!(query.calls().len(), 2);
    }

    #[test]
    fn mixed_labels_and_orphan_files_fail_without_partial_selection() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-mixed-orphan-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/orphan.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok("\n"), FakeQuery::ok("\n")]);
        let err = resolve(
            &strings(&["//z:z", "pkg/orphan.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect_err("orphan");
        assert_eq!(
            err,
            ResolveError::NoOwner {
                files: strings(&["pkg/orphan.py"]),
                labels: strings(&["//pkg:orphan.py"]),
            }
        );
        assert_eq!(query.calls().len(), 2);
    }

    #[test]
    fn file_after_a_packaged_file_without_package_fails_before_query() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-batch-no-package-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "docs/guide.md", "# guide\n").unwrap();
        let query = NeverQuery;
        let err = resolve(
            &strings(&["pkg/a.py", "docs/guide.md"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect_err("no package");
        assert_eq!(
            err,
            ResolveError::NotAPackage {
                scope: "docs/guide.md".to_owned(),
            }
        );
    }

    #[test]
    fn root_file_maps_to_root_package_label() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-root-file-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "BUILD.bazel", "").unwrap();
        write(&workspace, "top.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule("//:lib", &["//:top.py"], &[]),
            graph_rule("//pkg:lib", &["//pkg:top.py"], &[]),
        ]))]);
        let got = resolve(&strings(&["top.py"]), &tree(&workspace), &query, &[]).expect("resolve");
        assert_eq!(got.targets, strings(&["//:lib"]));
    }

    #[test]
    fn build_file_text_is_never_consulted() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-build-text-");
        let workspace = scratch.path().to_path_buf();
        write(
            &workspace,
            "pkg/BUILD.bazel",
            "# owner: //decoy:not_real\nmy_files = glob([\"*.py\"])\n",
        )
        .unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule("//pkg:real", &["//pkg:a.py"], &[]),
            graph_rule("//decoy:not_real", &["//decoy:a.py"], &[]),
        ]))]);
        let got =
            resolve(&strings(&["pkg/a.py"]), &tree(&workspace), &query, &[]).expect("resolve");
        assert_eq!(got.targets, strings(&["//pkg:real"]));
    }

    #[test]
    fn directory_becomes_recursive_pattern_without_query_or_listing() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-dir-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "src/nested/deep.py", "x = 1\n").unwrap();
        write(&workspace, "src/nested/BUILD.bazel", "").unwrap();
        write(&workspace, "src/top.py", "x = 1\n").unwrap();
        let query = NeverQuery;
        let got = resolve(&strings(&["src"]), &tree(&workspace), &query, &[]).expect("resolve");
        assert_eq!(got.targets, strings(&["//src/..."]));
        assert_eq!(got.scope, Scope::ResolvedOwners(strings(&["//src/..."])));
    }

    #[test]
    fn workspace_root_directory_maps_to_repository_pattern() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-root-dir-");
        let workspace = scratch.path().to_path_buf();
        let query = NeverQuery;
        for root in [".", "./"] {
            let got = resolve(&strings(&[root]), &tree(&workspace), &query, &[]).expect("resolve");
            assert_eq!(got.targets, strings(&["//..."]), "root {root}");
        }
    }

    #[test]
    fn mixed_labels_and_paths_merge_sorted_and_deduplicated() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-mixed-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[graph_rule(
            "//pkg:lib",
            &["//pkg:a.py"],
            &[],
        )]))]);
        let got = resolve(
            &strings(&["//z:z", "pkg/a.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect("resolve");
        assert_eq!(got.targets, strings(&["//pkg:lib", "//z:z"]));
        assert_eq!(
            got.scope,
            Scope::ResolvedOwners(strings(&["//pkg:lib", "//z:z"]))
        );
    }

    #[test]
    fn missing_and_escaping_paths_fail() {
        let query = NeverQuery;
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-missing-");
        let workspace = scratch.path().to_path_buf();
        assert_eq!(
            resolve(&strings(&["nope.py"]), &tree(&workspace), &query, &[]).expect_err("missing"),
            ResolveError::PathNotFound {
                scope: "nope.py".to_owned(),
            }
        );
        for escaping in ["/abs/path.py", "../escape.py", "pkg/../../escape.py"] {
            assert_eq!(
                resolve(&strings(&[escaping]), &tree(&workspace), &query, &[]).expect_err("escape"),
                ResolveError::OutsideWorkspace {
                    scope: escaping.to_owned(),
                }
            );
        }
        assert_eq!(
            resolve(&strings(&[""]), &tree(&workspace), &query, &[]).expect_err("empty"),
            ResolveError::EmptyScope
        );
    }

    #[test]
    fn entries_that_are_neither_file_nor_dir_fail() {
        use crate::resolve::{resolve_for_test, resolve_run};
        use dx_os_sys_core::fs::link_dir;
        #[cfg(unix)]
        use dx_os_sys_core::fs::link_file;

        let scratch = dx_test_scratch::tempdir("dx-resolve-test-special-");
        let workspace = scratch.path();
        write(workspace, "dir/target.txt", "x\n").unwrap();
        link_dir(&workspace.join("dir"), &workspace.join("dir_link")).expect("dir link");
        #[cfg(unix)]
        link_file(
            &workspace.join("dir/target.txt"),
            &workspace.join("file_link"),
        )
        .expect("file link");
        for (root, scope) in [
            (workspace, "dir_link"),
            #[cfg(unix)]
            (workspace, "file_link"),
            #[cfg(unix)]
            (Path::new("/dev"), "null"),
        ] {
            let scopes = strings(&[scope]);
            let expected = ResolveError::NotFileOrDir {
                scope: scope.to_owned(),
            };
            for (command, result) in [
                (
                    "resolve",
                    resolve(&scopes, &tree(root), &NeverQuery, &[]).map(drop),
                ),
                (
                    "test",
                    resolve_for_test(&scopes, &tree(root), &NeverQuery, &[]).map(drop),
                ),
                (
                    "run",
                    resolve_run(&scopes, root, &NeverQuery, &[]).map(drop),
                ),
            ] {
                assert_eq!(result.expect_err(scope), expected, "{command}");
            }
        }
    }

    #[test]
    fn control_characters_in_names_fail_before_query() {
        use std::fs;
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-control-");
        let workspace = scratch.path().to_path_buf();
        assert_eq!(
            fs::read_dir(&workspace).expect("read workspace").count(),
            0,
            "no scope below names a real file, so the rejection never needed one"
        );
        let query = FakeQuery::new(Vec::new());
        for scope in [
            "a\nb.py",
            "a\u{1}b.py",
            "pkg/a\rb.py",
            "pkg/del\u{7f}.py",
            "pkg/dir\u{1}t",
        ] {
            assert_eq!(
                resolve(&strings(&[scope]), &tree(&workspace), &query, &[])
                    .expect_err("control character"),
                ResolveError::UnsupportedName {
                    scope: scope.to_owned(),
                },
                "{scope:?}"
            );
        }
        assert!(
            query.calls().is_empty(),
            "invalid names never reach a Bazel query"
        );
    }

    #[test]
    fn unicode_and_space_names_still_resolve() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-unicode-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/na\u{ef}ve file.py", "x = 1\n").unwrap();
        write(&workspace, "src/\u{fc}n\u{ef}code dir/nested.py", "x = 1\n").unwrap();
        write(&workspace, "src/\u{fc}n\u{ef}code dir/BUILD.bazel", "").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[graph_rule(
            "//pkg:lib",
            &["//pkg:na\u{ef}ve file.py"],
            &[],
        )]))]);
        let got = resolve(
            &strings(&["pkg/na\u{ef}ve file.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect("resolve");
        assert_eq!(
            got.targets,
            strings(&["//pkg:lib"]),
            "unicode and spaces stay inside the label"
        );
        let never_query = NeverQuery;
        let dir_got = resolve(
            &strings(&["src/\u{fc}n\u{ef}code dir"]),
            &tree(&workspace),
            &never_query,
            &[],
        )
        .expect("resolve");
        assert_eq!(
            dir_got.targets,
            strings(&["//src/\u{fc}n\u{ef}code dir/..."])
        );
    }

    #[test]
    fn ownerless_files_suggest_explicit_labels() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-no-owner-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/orphan.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok("\n"), FakeQuery::ok("\n")]);
        let err = resolve(&strings(&["pkg/orphan.py"]), &tree(&workspace), &query, &[])
            .expect_err("orphan");
        assert_eq!(
            err,
            ResolveError::NoOwner {
                files: strings(&["pkg/orphan.py"]),
                labels: strings(&["//pkg:orphan.py"]),
            }
        );
        assert!(err.to_string().contains("explicit target label"));
    }

    #[test]
    fn file_labels_use_the_nearest_enclosing_package() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-pkg-labels-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/src/deep/b.py", "x = 1\n").unwrap();
        write(&workspace, "BUILD.bazel", "").unwrap();
        write(&workspace, "top.py", "x = 1\n").unwrap();
        assert_eq!(
            file_label(&workspace, "pkg/a.py", "pkg/a.py").expect("label"),
            "//pkg:a.py"
        );
        assert_eq!(
            file_label(&workspace, "pkg/src/deep/b.py", "pkg/src/deep/b.py").expect("label"),
            "//pkg:src/deep/b.py"
        );
        assert_eq!(
            file_label(&workspace, "top.py", "top.py").expect("label"),
            "//:top.py"
        );
        assert_eq!(dir_pattern(""), "//...");
        assert_eq!(dir_pattern("src"), "//src/...");
        assert_eq!(normalize_rel("./pkg/./a.py").expect("dots"), "pkg/a.py");
        assert_eq!(normalize_rel("pkg//a.py").expect("doubles"), "pkg/a.py");
    }

    #[test]
    fn bare_build_marker_and_nearest_package_win() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-pkg-markers-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "legacy/BUILD", "").unwrap();
        write(&workspace, "legacy/a.py", "x = 1\n").unwrap();
        write(&workspace, "outer/BUILD.bazel", "").unwrap();
        write(&workspace, "outer/inner/BUILD.bazel", "").unwrap();
        write(&workspace, "outer/inner/a.py", "x = 1\n").unwrap();
        write(&workspace, "outer/loose.py", "x = 1\n").unwrap();
        assert_eq!(
            file_label(&workspace, "legacy/a.py", "legacy/a.py").expect("label"),
            "//legacy:a.py"
        );
        assert_eq!(
            file_label(&workspace, "outer/inner/a.py", "outer/inner/a.py").expect("label"),
            "//outer/inner:a.py"
        );
        assert_eq!(
            file_label(&workspace, "outer/loose.py", "outer/loose.py").expect("label"),
            "//outer:loose.py"
        );
    }

    #[test]
    fn files_without_any_enclosing_package_fail() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-no-package-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "docs/guide.md", "# guide\n").unwrap();
        write(&workspace, "other/BUILD.bazel", "").unwrap();
        let err = resolve(
            &strings(&["docs/guide.md"]),
            &tree(&workspace),
            &NeverQuery,
            &[],
        )
        .expect_err("no package");
        assert_eq!(
            err,
            ResolveError::NotAPackage {
                scope: "docs/guide.md".to_owned(),
            }
        );
        assert!(err.to_string().contains("not a package"), "{err}");
    }
}
