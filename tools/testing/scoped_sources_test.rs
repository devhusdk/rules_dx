use core::cell::RefCell;
use std::io;
use std::path::Path;

use dx_nested as nested;
use dx_plan::resolve::{QueryResult, QueryRunner, with_source_labels};

#[cfg(test)]
mod tests {
    use super::*;

    struct NestedQuery<'case> {
        case: &'case nested::Case,
        exits: RefCell<Vec<(Option<i32>, String)>>,
    }

    impl QueryRunner for NestedQuery<'_> {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            let verb = argv
                .iter()
                .position(|arg| arg == "query")
                .unwrap_or(argv.len());
            let query: Vec<&str> = argv
                .get(verb..)
                .unwrap_or_default()
                .iter()
                .map(String::as_str)
                .collect();
            let run = self.case.bazel(&query);
            self.exits
                .borrow_mut()
                .push((run.status.code(), run.stderr.clone()));
            Ok(QueryResult {
                code: run.status.code(),
                stderr: run.stderr.into_bytes(),
                stdout: run.stdout.into_bytes(),
            })
        }
    }

    #[test]
    fn scoped_sources_skip_the_select_branches_of_external_aliases() {
        let case = nested::case("scoped_sources");
        case.write(
            "MODULE.bazel",
            "module(name = \"scoped\")\n\npoison = use_repo_rule(\"//:repos.bzl\", \"poison\")\npoison(name = \"poison\")\n\nhub = use_repo_rule(\"//:repos.bzl\", \"hub\")\nhub(name = \"hub\")\n",
        );
        case.write(
            "repos.bzl",
            r#"def _poison_impl(_rctx):
    fail("fetched @poison")

poison = repository_rule(implementation = _poison_impl)

def _hub_impl(rctx):
    rctx.file("BUILD.bazel", """config_setting(name = "on", define_values = {"poison": "on"})

alias(
    name = "lib",
    actual = select({":on": "@poison//:lib", "//conditions:default": ":off"}),
    visibility = ["//visibility:public"],
)

filegroup(name = "off", visibility = ["//visibility:public"])
""")

hub = repository_rule(implementation = _hub_impl)
"#,
        );
        case.write(
            "BUILD.bazel",
            "alias(name = \"local\", actual = \"local.txt\")\n\nfilegroup(name = \"app\", srcs = [\"app.txt\", \":local\", \"@hub//:lib\"])\n",
        );
        case.write("app.txt", "");
        case.write("local.txt", "");
        let runner = NestedQuery {
            case: &case,
            exits: RefCell::new(Vec::new()),
        };
        let widened = with_source_labels(&["//:app".to_owned()], case.root(), &runner, &[])
            .expect("scoped sources resolve");
        assert_eq!(
            widened,
            ["//:app", "//:app.txt", "//:local.txt"].map(str::to_owned)
        );
        let exits = runner.exits.borrow();
        assert!(!exits.is_empty(), "no query ran");
        for &(code, ref stderr) in exits.iter() {
            assert_eq!(code, Some(0), "{stderr}");
        }
    }
}
