use std::path::Path;

use super::graph_cache::GraphCache;
use super::{QueryFailure, QueryRunner, ResolveError, parse_owners};
use dx_path::state::SCOPED_SOURCES;
use std::io::Write;

/// Quote set.
#[must_use]
#[inline]
pub fn quote_set(items: &[String]) -> String {
    let mut sorted: Vec<&String> = items.iter().collect();
    sorted.sort();
    sorted
        .iter()
        .map(|item| quote_label(item))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn quote_label(label: &str) -> String {
    dx_codegen::quote_label(label)
}

#[expect(clippy::disallowed_methods, reason = "query takes no build settings")]
fn query_argv(expression: &str, startup_options: &[String]) -> Vec<String> {
    let mut argv = dx_process::startup_argv(startup_options);
    argv.push("query".to_owned());
    argv.push("--".to_owned());
    argv.push(expression.to_owned());
    argv
}

pub(crate) fn run_label_query(
    expression: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let argv = query_argv(expression, startup_options);
    let result = ResolveError::run(runner, &argv, workspace, expression)?;
    parse_owners(&result.stdout, expression)
}

/// Run label query file.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[expect(clippy::disallowed_methods, reason = "query takes no build settings")]
#[inline]
pub fn run_label_query_file(
    expression: &str,
    label: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    run_query_file(expression, label, workspace, runner, None, |file| {
        let mut argv = dx_process::startup_argv(startup_options);
        argv.push("query".to_owned());
        argv.push(format!("--query_file={}", file.display()));
        Ok(argv)
    })
}

#[expect(clippy::disallowed_methods, reason = "query takes no build settings")]
pub(crate) fn run_partial_label_query_file(
    expression: &str,
    label: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let mut key = dx_process::startup_argv(startup_options);
    key.push(expression.to_owned());
    let cache = GraphCache::new(workspace, SCOPED_SOURCES, &key);
    if let Some(stdout) = cache.read() {
        return parse_owners(&stdout, label);
    }
    let file = write_query_file(expression, label)?;
    let mut argv = dx_process::startup_argv(startup_options);
    argv.push("query".to_owned());
    argv.push("--keep_going".to_owned());
    argv.push(format!("--query_file={}", file.path().display()));
    let result = ResolveError::run_partial(runner, &argv, workspace, label)?;
    if result.code == Some(0i32) {
        cache.write(&result.stdout);
    }
    parse_owners(&result.stdout, label)
}

fn write_query_file(
    expression: &str,
    label: &str,
) -> Result<tempfile::NamedTempFile, ResolveError> {
    let prepare = |detail: String| ResolveError::query(label, QueryFailure::Prepare { detail });
    let mut file = tempfile::NamedTempFile::new()
        .map_err(|error| prepare(format!("cannot write the query file: {error}")))?;
    Write::write_all(&mut file, expression.as_bytes())
        .map_err(|error| prepare(format!("cannot write the query file: {error}")))?;
    Ok(file)
}

pub(crate) fn run_query_file(
    expression: &str,
    label: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    cache: Option<&GraphCache>,
    build_argv: impl FnOnce(&Path) -> Result<Vec<String>, ResolveError>,
) -> Result<Vec<String>, ResolveError> {
    if let Some(stdout) = cache.and_then(GraphCache::read) {
        return parse_owners(&stdout, label);
    }
    let file = write_query_file(expression, label)?;
    let argv = build_argv(file.path())?;
    let result = ResolveError::run(runner, &argv, workspace, label)?;
    let owners = parse_owners(&result.stdout, label)?;
    if let Some(graph_cache) = cache {
        graph_cache.write(&result.stdout);
    }
    Ok(owners)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::{FakeQuery, QueryFailure, QueryResult, first_line, resolve};
    use core::cell::RefCell;
    use dx_test_scratch::write;
    use dx_testing::cli::strings;
    use std::io::{self, Error, ErrorKind};

    #[test]
    fn randomized_query_order_yields_identical_argv() {
        struct Capturing {
            output: QueryResult,
            seen: RefCell<Vec<Vec<String>>>,
        }
        impl QueryRunner for Capturing {
            fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
                None
            }
            fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
                None
            }
            fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
                self.run_query(argv, cwd)
            }
            fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
                self.seen.borrow_mut().push(argv.to_vec());
                let _: &Path = cwd;
                Ok(QueryResult {
                    code: self.output.code,
                    stdout: self.output.stdout.clone(),
                    stderr: self.output.stderr.clone(),
                })
            }
        }
        let forward = strings(&["//pkg:b.py", "//pkg:a.py", "//pkg:c.py"]);
        let reversed = strings(&["//pkg:c.py", "//pkg:a.py", "//pkg:b.py"]);
        let rotated = strings(&["//pkg:a.py", "//pkg:c.py", "//pkg:b.py"]);
        assert_eq!(quote_set(&forward), quote_set(&reversed));
        assert_eq!(quote_set(&forward), quote_set(&rotated));
        let shuffled_outputs = [
            "//pkg:a\n//pkg:b\n//pkg:c\n",
            "//pkg:c\n//pkg:a\n//pkg:b\n",
            "//pkg:b\n//pkg:c\n//pkg:a\n//pkg:b\n",
        ];
        let mut parsed = Vec::new();
        for stdout in shuffled_outputs {
            let owners = parse_owners(stdout.as_bytes(), "owners").expect("parse owners");
            assert_eq!(owners, vec!["//pkg:a", "//pkg:b", "//pkg:c"]);
            parsed.push(owners);
        }
        assert_eq!(parsed[0], parsed[1]);
        assert_eq!(parsed[0], parsed[2]);
        let workspace = dx_test_scratch::scratch("dx-resolve-test-query-order-")
            .unwrap()
            .path()
            .to_path_buf();
        let mut argvs = Vec::new();
        for stdout in shuffled_outputs {
            let runner = Capturing {
                output: QueryResult {
                    code: Some(0i32),
                    stdout: stdout.as_bytes().to_vec(),
                    stderr: Vec::new(),
                },
                seen: RefCell::new(Vec::new()),
            };
            let owners = run_label_query("owners", &workspace, &runner, &[]).expect("query");
            assert_eq!(owners, vec!["//pkg:a", "//pkg:b", "//pkg:c"]);
            assert_eq!(runner.seen.borrow().len(), 1);
            argvs.push(runner.seen.borrow()[0].clone());
        }
        assert_eq!(argvs[0], argvs[1]);
        assert_eq!(argvs[0], argvs[2]);
    }

    #[test]
    fn query_failures_keep_the_bazel_status_and_a_bounded_excerpt() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-query-fail-").unwrap();
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let label = "kind('rule', //...)";
        let query = FakeQuery::new(vec![QueryResult {
            code: Some(7i32),
            stdout: b"//pkg:partial\n".to_vec(),
            stderr: b"Loading: 0 packages loaded\nERROR: no such package 'pkg'\nERROR: Evaluation of query failed\n".to_vec(),
        }]);
        let err = resolve(&strings(&["pkg/a.py"]), &workspace, &query, &[]).expect_err("failed");
        assert_eq!(
            err,
            ResolveError::QueryFailed {
                label: label.to_owned(),
                failure: QueryFailure::exit_for_test(
                    7,
                    "Loading: 0 packages loaded\nERROR: no such package 'pkg'\nERROR: Evaluation of query failed"
                ),
            }
        );
        assert_eq!(
            err.to_string(),
            format!("query {label} failed: Bazel exited 7")
        );
        let signal_query = FakeQuery::new(vec![QueryResult {
            code: None,
            stdout: Vec::new(),
            stderr: Vec::new(),
        }]);
        let signal_err =
            resolve(&strings(&["pkg/a.py"]), &workspace, &signal_query, &[]).expect_err("signal");
        assert_eq!(
            signal_err,
            ResolveError::QueryFailed {
                label: label.to_owned(),
                failure: QueryFailure::Exit {
                    status: None,
                    excerpt: None,
                },
            }
        );
        assert!(
            signal_err.to_string().ends_with(
                "Bazel terminated by signal; cause unknown: Bazel printed no diagnostic"
            ),
            "{signal_err}"
        );
        let utf8_query = FakeQuery::new(vec![QueryResult {
            code: Some(0i32),
            stdout: vec![0xff, 0xfe],
            stderr: Vec::new(),
        }]);
        let utf8_err =
            resolve(&strings(&["pkg/a.py"]), &workspace, &utf8_query, &[]).expect_err("non-utf8");
        assert_eq!(
            utf8_err,
            ResolveError::QueryFailed {
                label: label.to_owned(),
                failure: QueryFailure::Output {
                    detail: "query output is not UTF-8".to_owned(),
                },
            }
        );
    }

    #[test]
    fn a_query_that_cannot_launch_is_typed_as_a_launch_failure() {
        struct Missing;
        impl QueryRunner for Missing {
            fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
                None
            }
            fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
                None
            }
            fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
                self.run_query(argv, cwd)
            }
            fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
                Err(Error::new(ErrorKind::NotFound, "bazel: not found"))
            }
        }
        let scratch = dx_test_scratch::scratch("dx-resolve-test-query-launch-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let err = run_label_query("owners", &workspace, &Missing, &[]).expect_err("launch");
        assert_eq!(
            err,
            ResolveError::QueryFailed {
                label: "owners".to_owned(),
                failure: QueryFailure::Launch {
                    detail: "bazel: not found; install Bazelisk as `bazel`, then run dx status"
                        .to_owned(),
                },
            }
        );
        assert_eq!(
            err.to_string(),
            "query owners failed: could not launch Bazel: bazel: not found; install Bazelisk as `bazel`, then run dx status"
        );
    }

    #[test]
    fn empty_stderr_reports_a_default_diagnostic() {
        assert_eq!(first_line(b""), "no Bazel diagnostic");
        assert_eq!(first_line(b"\n  \n"), "no Bazel diagnostic");
        let long = format!("x: {}", "y".repeat(400));
        let got = first_line(long.as_bytes());
        assert!(got.len() <= 303, "bounded: {}", got.len());
        assert!(got.ends_with("..."));
    }

    #[test]
    fn a_wide_character_on_the_truncation_edge_is_not_split() {
        let mut stderr = "x".repeat(298);
        stderr.push('\u{20ac}');
        stderr.push_str("ERROR: /home/u/pkg/BUILD.bazel");
        let got = first_line(stderr.as_bytes());
        assert_eq!(got, format!("{}...", "x".repeat(298)));
        assert!(got.len() <= 301, "bounded: {}", got.len());
    }
}
