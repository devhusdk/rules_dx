use dx_adopt::dependency_sets::ResolvedSet;
use dx_error::DxError;
use dx_path::bazel_package::is_package_dir;
use dx_plan::resolve::{QueryRunner, ResolveError, RuleGraph};
use dx_update::backend::{JuliaTargets, UvClosure};
use std::path::Path;

const RESOLVE: &str = "julia_pkg_resolve";
const RESOLVE_TEST: &str = "julia_pkg_resolve_test";

pub(crate) fn julia_closure(
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    startup_options: &[String],
    set: &ResolvedSet,
) -> UvClosure {
    let julia = if is_package_dir(&workspace.join(&set.dir)) {
        targets(workspace, query_runner, startup_options, &set.dir).unwrap_or_else(|error| {
            JuliaTargets {
                unread: Some(DxError::failure(error.with_cause())),
                ..JuliaTargets::default()
            }
        })
    } else {
        JuliaTargets::default()
    };
    UvClosure {
        julia,
        ..UvClosure::default()
    }
}

fn targets(
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    startup_options: &[String],
    dir: &str,
) -> Result<JuliaTargets, ResolveError> {
    let package = if dir == "." { "" } else { dir };
    let graph = RuleGraph::load_packages(
        workspace,
        query_runner,
        startup_options,
        &[format!("//{package}:x")],
    )?;
    let of_kind = |class| Ok(graph.target_of_kind(class, &[])?.map(str::to_owned));
    Ok(JuliaTargets {
        resolve: of_kind(RESOLVE)?,
        resolve_test: of_kind(RESOLVE_TEST)?,
        unread: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_adopt::dependency_sets::Ecosystem;
    use dx_plan::resolve::QueryResult;
    use dx_testing::cli::{graph_rule_of_kind, graph_stdout};
    use std::io;

    struct Answer(QueryResult);

    impl QueryRunner for Answer {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(self.0.clone())
        }
    }

    fn found(build: Option<&str>, code: i32, rules: &[(&str, &str)], stderr: &str) -> JuliaTargets {
        let scratch = dx_test_scratch::tempdir("julia-targets-");
        if let Some(text) = build {
            dx_test_scratch::write_file(scratch.path(), "app/BUILD.bazel", text);
        }
        let graph: Vec<_> = rules
            .iter()
            .map(|&(name, class)| graph_rule_of_kind(name, class, &[], &[]))
            .collect();
        let query = Answer(QueryResult {
            code: Some(code),
            stdout: graph_stdout(&graph).into_bytes(),
            stderr: stderr.as_bytes().to_vec(),
        });
        let set = ResolvedSet {
            name: "julia".to_owned(),
            ecosystem: Ecosystem::Julia,
            dir: "app".to_owned(),
            manifests: Vec::new(),
            locks: Vec::new(),
            repository: None,
            unread: None,
        };
        julia_closure(scratch.path(), &query, &[], &set).julia
    }

    #[test]
    fn the_graph_names_the_targets() {
        let both = [
            ("//app:from_macro", RESOLVE),
            ("//app:from_macro_test", RESOLVE_TEST),
        ];
        let named = JuliaTargets {
            resolve: Some("//app:from_macro".to_owned()),
            resolve_test: Some("//app:from_macro_test".to_owned()),
            unread: None,
        };
        for (build, rules, want) in [
            (Some("my_julia_macro()"), &both[..], named),
            (
                Some("# julia_pkg_resolve(name = \"old\")"),
                &[],
                JuliaTargets::default(),
            ),
            (None, &both[..], JuliaTargets::default()),
        ] {
            assert_eq!(found(build, 0, rules, ""), want, "{build:?}");
        }
    }

    #[test]
    fn a_graph_that_does_not_load_is_not_an_empty_one() {
        for code in [3, 7] {
            let stderr = "ERROR: /w/app/BUILD.bazel:1:1: name 'x' is not defined\nERROR: error loading package 'app': bad\n";
            let targets = found(Some("x()"), code, &[], stderr);
            assert_eq!((targets.resolve, targets.resolve_test), (None, None));
            let unread = targets.unread.expect("a reason").to_string();
            assert!(unread.contains("name 'x' is not defined"), "{unread}");
        }
    }
}
