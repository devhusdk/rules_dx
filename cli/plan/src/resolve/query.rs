use alloc::collections::BTreeSet;
use dx_process::SettinglessVerb;
use std::path::Path;

use super::rule_graph::{fetch_missing, launcher_head, unfetched};
use super::{QueryFailure, QueryResult, QueryRunner, ResolveError, parse_owners};
use std::io::{self, Write};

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

fn query_argv(expression: &str, startup_options: &[String]) -> Vec<String> {
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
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

#[inline]
pub fn run_label_query_file(
    expression: &str,
    label: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let file = write_query_file(expression, label)?;
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.push(query_file_option(&file));
    let result = ResolveError::run(runner, &argv, workspace, label)?;
    parse_owners(&result.stdout, label)
}

pub(crate) fn run_partial_query_file(
    expression: &str,
    flags: &[&str],
    label: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<QueryResult, ResolveError> {
    let (argv, _file) = partial_query_argv(expression, flags, label, startup_options)?;
    run_partial(&argv, label, workspace, runner)
}

pub(crate) fn query_without_fetching(
    expression: &str,
    flags: &[&str],
    label: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<QueryResult, ResolveError> {
    let (argv, _file) = partial_query_argv(expression, flags, label, startup_options)?;
    ResolveError::run_partial(runner, &argv, workspace, label)
}

fn partial_query_argv(
    expression: &str,
    flags: &[&str],
    label: &str,
    startup_options: &[String],
) -> Result<(Vec<String>, tempfile::NamedTempFile), ResolveError> {
    let file = write_query_file(expression, label)?;
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(["--keep_going", "--repository_disable_download"].map(str::to_owned));
    argv.extend(flags.iter().map(|flag| (*flag).to_owned()));
    argv.push(query_file_option(&file));
    Ok((argv, file))
}

fn run_partial(
    argv: &[String],
    label: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
) -> Result<QueryResult, ResolveError> {
    let mut result = ResolveError::run_partial(runner, argv, workspace, label)?;
    let head = launcher_head(argv).unwrap_or_default();
    let (mut targets, mut loads) = (BTreeSet::new(), BTreeSet::new());
    loop {
        let found = unfetched(workspace, &result.stderr);
        if found.repos.is_empty() {
            break;
        }
        let new_targets: Vec<String> = found
            .users
            .into_iter()
            .chain(found.packages)
            .filter(|target| !targets.contains(target))
            .collect();
        let new_loads: BTreeSet<String> = found.loads.difference(&loads).cloned().collect();
        if new_targets.is_empty() && new_loads.is_empty() {
            break;
        }
        fetch_missing(
            runner,
            head,
            runner.build_options(),
            workspace,
            new_targets.iter().map(String::as_str),
            &new_loads,
        )
        .map_err(|error| ResolveError::query(label, QueryFailure::launch(&error)))?;
        targets.extend(new_targets);
        loads.extend(new_loads);
        result = ResolveError::run_partial(runner, argv, workspace, label)?;
    }
    Ok(result)
}

pub fn run_with_query_file(
    mut argv: Vec<String>,
    expression: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
) -> io::Result<QueryResult> {
    let mut file = tempfile::NamedTempFile::new()?;
    Write::write_all(&mut file, expression.as_bytes())?;
    argv.push(query_file_option(&file));
    runner.run_query(&argv, workspace)
}

pub(crate) fn query_file_option(file: &tempfile::NamedTempFile) -> String {
    format!("--query_file={}", file.path().display())
}

pub(crate) fn write_query_file(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::BuildMode;
    use crate::resolve::rule_graph::packages_expression;
    use crate::resolve::types::KEEP_GOING_PARTIAL;
    use crate::resolve::{FakeQuery, resolve, tree, with_analysis_query};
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
            fn fetch_registry_files(&self, urls: &[String]) -> Vec<Option<Vec<u8>>> {
                vec![None; urls.len()]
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
    fn partial_label_queries_fetch_what_their_users_build_and_what_their_packages_load() {
        let referenced = "ERROR: /o/external/hub/BUILD.bazel:2:6: no such package '@@crate//': java.io.IOException: Failed to download repository @@crate: download is disabled. and referenced by '@@hub//:tool'\nERROR: Evaluation of query failed\n";
        let loaded = "ERROR: /o/external/bazel_tools/tools/build_defs/repo/http.bzl:203:45: An error occurred during the fetch of repository 'rules_pkg+':\nError in download_and_extract: java.io.IOException: Failed to download repository @@rules_pkg+: download is disabled.\nERROR: no such package '@@rules_pkg+//pkg': java.io.IOException: Failed to download repository @@rules_pkg+: download is disabled.\n";
        let both = format!("{referenced}{loaded}");
        let coloured = FakeQuery::coloured(&both);
        let cases: [(&str, &str, &[&str], &[&str]); 4] = [
            (
                "coloured",
                &coloured,
                &["--target_pattern_file=", "--repo=@@rules_pkg+"],
                &[],
            ),
            (
                "user",
                referenced,
                &["--target_pattern_file="],
                &["--repo="],
            ),
            (
                "load",
                loaded,
                &["--repo=@@rules_pkg+"],
                &["--target_pattern_file="],
            ),
            (
                "both",
                &both,
                &["--target_pattern_file=", "--repo=@@rules_pkg+"],
                &[],
            ),
        ];
        for (case, stderr, wanted, unwanted) in cases {
            let scratch = dx_test_scratch::tempdir("dx-resolve-test-query-offline-");
            let partial = |stdout: &[u8]| QueryResult {
                code: Some(KEEP_GOING_PARTIAL),
                stdout: stdout.to_vec(),
                stderr: stderr.as_bytes().to_vec(),
            };
            let fetches = wanted.len();
            let mut outputs = vec![partial(b"//pkg:a\n")];
            outputs.extend(core::iter::repeat_with(|| FakeQuery::ok("")).take(fetches));
            outputs.push(partial(b"//pkg:a\n//pkg:b\n"));
            let query = FakeQuery::new(outputs);
            let labels = run_partial_query_file(
                "kind(rule, rdeps(//..., set(\"//tc:type\"))) intersect //...",
                &[],
                "users",
                scratch.path(),
                &query,
                &[],
            )
            .and_then(|result| parse_owners(&result.stdout, "users"))
            .expect("query");
            assert_eq!(labels, vec!["//pkg:a", "//pkg:b"], "{case}");
            let calls = query.calls();
            assert_eq!(calls.len(), fetches + 2, "{case}: {calls:?}");
            for (argv, _) in [&calls[0], &calls[fetches + 1]] {
                assert!(argv.contains(&"query".to_owned()), "{case}: {argv:?}");
                assert!(
                    argv.contains(&"--repository_disable_download".to_owned()),
                    "{case}: {argv:?}"
                );
            }
            let fetch_args: Vec<&String> = calls[1..=fetches]
                .iter()
                .flat_map(|(argv, _)| {
                    assert!(argv.contains(&"fetch".to_owned()), "{case}: {argv:?}");
                    assert!(
                        !argv.contains(&"--repository_disable_download".to_owned()),
                        "{case}: {argv:?}"
                    );
                    argv
                })
                .collect();
            for flag in wanted {
                assert!(
                    fetch_args.iter().any(|arg| arg.starts_with(flag)),
                    "{case}: {flag} in {fetch_args:?}"
                );
            }
            for flag in unwanted {
                assert!(
                    !fetch_args.iter().any(|arg| arg.starts_with(flag)),
                    "{case}: {flag} in {fetch_args:?}"
                );
            }
        }
    }

    #[test]
    fn a_folder_that_only_lacks_downloads_is_fetched_beside_one_with_broken_packages() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-query-folders-");
        let missing = "ERROR: no such package '@@rules_go+//go': java.io.IOException: Failed to download repository @@rules_go+: download is disabled.\nERROR: error loading package 'cli/bep': Encountered error while reading extension file 'dx_bep/data.bzl': no such package '@@rules_rs++crate+dx_crates//dx_bep': no such package '@@rules_rs+//rs': java.io.IOException: Failed to download repository @@rules_rs+: download is disabled.\nERROR: Skipping '//gazelle/...': no targets found beneath 'gazelle'\n";
        for stderr in [missing.to_owned(), FakeQuery::coloured(missing)] {
            let query = FakeQuery::new(vec![
                QueryResult {
                    code: Some(KEEP_GOING_PARTIAL),
                    ..FakeQuery::failed(&stderr)
                },
                FakeQuery::ok(""),
                FakeQuery::ok(""),
                FakeQuery::ok("//cli/bep:bep\n//gazelle:gazelle\n"),
            ]);
            let result = run_partial_query_file(
                "set(//cli/... //gazelle/...)",
                &[],
                "folders",
                scratch.path(),
                &query,
                &[],
            )
            .expect("query");
            assert_eq!(
                parse_owners(&result.stdout, "folders"),
                Ok(strings(&["//cli/bep:bep", "//gazelle:gazelle"]))
            );
            let fetched: Vec<String> = query
                .calls()
                .into_iter()
                .flat_map(|(argv, _)| argv)
                .filter(|arg| arg.starts_with("--repo="))
                .collect();
            assert_eq!(fetched, ["--repo=@@rules_go+"]);
        }
    }

    #[test]
    fn host_fetches_analyze_with_the_build_options_of_the_run() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-query-fetch-options-");
        let unfetched = "ERROR: /o/external/hub/BUILD.bazel:2:6: no such package '@@crate//': java.io.IOException: Failed to download repository @@crate: download is disabled. and referenced by '@@hub//:tool'\n";
        let query = FakeQuery::new(vec![
            QueryResult {
                code: Some(KEEP_GOING_PARTIAL),
                stdout: Vec::new(),
                stderr: unfetched.as_bytes().to_vec(),
            },
            FakeQuery::ok(""),
            FakeQuery::ok("//pkg:a\n"),
        ]);
        let options = strings(&[
            "--allow_analysis_cache_discard=false",
            "--config=ci",
            "--//config:cross_tests",
            "--nobuild_runfile_links",
        ]);
        let labels = with_analysis_query(&query, &options, BuildMode::Dev, |runner| {
            let result =
                run_partial_query_file("//pkg:a", &[], "users", scratch.path(), runner, &[])?;
            parse_owners(&result.stdout, "users")
        })
        .expect("query");
        assert_eq!(labels, vec!["//pkg:a"]);
        let calls = query.calls();
        let fetch = &calls[1].0;
        assert!(fetch.contains(&"fetch".to_owned()), "{fetch:?}");
        for option in &options {
            assert!(fetch.contains(option), "{option}: {fetch:?}");
        }
    }

    #[test]
    fn query_failures_keep_the_bazel_status_and_a_bounded_excerpt() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-query-fail-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let label = packages_expression(&strings(&["//pkg:a.py"]));
        let query = FakeQuery::new(vec![QueryResult {
            code: Some(7i32),
            stdout: b"//pkg:partial\n".to_vec(),
            stderr: b"Loading: 0 packages loaded\nERROR: no such package 'pkg'\nERROR: Evaluation of query failed\n".to_vec(),
        }]);
        let err =
            resolve(&strings(&["pkg/a.py"]), &tree(&workspace), &query, &[]).expect_err("failed");
        assert_eq!(
            err,
            ResolveError::QueryFailed {
                label: label.clone(),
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
        let signal_err = resolve(
            &strings(&["pkg/a.py"]),
            &tree(&workspace),
            &signal_query,
            &[],
        )
        .expect_err("signal");
        assert_eq!(
            signal_err,
            ResolveError::QueryFailed {
                label: label.clone(),
                failure: QueryFailure::Exit {
                    status: None,
                    excerpt: None,
                    location: None,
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
        let utf8_err = resolve(&strings(&["pkg/a.py"]), &tree(&workspace), &utf8_query, &[])
            .expect_err("non-utf8");
        assert_eq!(
            utf8_err,
            ResolveError::QueryFailed {
                label,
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
            fn fetch_registry_files(&self, urls: &[String]) -> Vec<Option<Vec<u8>>> {
                vec![None; urls.len()]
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
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-query-launch-");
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
}
