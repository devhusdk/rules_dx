use core::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::rule_graph::{is_graph_query, is_main_graph_query};
use super::types::KEEP_GOING_PARTIAL;
use super::{QueryResult, QueryRunner};
use dx_source_stamp::QueryMemo;

const FETCH: &str = "fetch";

const QUERY_FILE: &str = "--query_file=";

pub struct MemoizedGraphQuery<'a> {
    cache: RefCell<Vec<(Vec<String>, PathBuf, QueryResult)>>,
    inner: &'a dyn QueryRunner,
}

impl core::fmt::Debug for MemoizedGraphQuery<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MemoizedGraphQuery").finish_non_exhaustive()
    }
}

impl<'a> MemoizedGraphQuery<'a> {
    #[inline]
    pub fn invalidate(&self) {
        self.cache.borrow_mut().clear();
        if let Some(memo) = self.inner.query_memo() {
            memo.restamp();
        }
    }

    #[inline]
    pub fn new(inner: &'a dyn QueryRunner) -> Self {
        MemoizedGraphQuery {
            inner,
            cache: RefCell::new(Vec::new()),
        }
    }
}

impl QueryRunner for MemoizedGraphQuery<'_> {
    #[inline]
    fn bazel_runs(&self) -> usize {
        self.inner.bazel_runs()
    }

    #[inline]
    fn fetch_registry_file(&self, url: &str) -> Option<Vec<u8>> {
        self.inner.fetch_registry_file(url)
    }

    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    #[inline]
    fn build_options(&self) -> &[String] {
        self.inner.build_options()
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }

    #[inline]
    fn query_memo(&self) -> Option<&QueryMemo> {
        self.inner.query_memo()
    }

    #[inline]
    fn run_memoized(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.cached(argv, cwd, || self.inner.run_memoized(argv, cwd))
    }

    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.cached(argv, cwd, || self.inner.run_query(argv, cwd))
    }
}

impl MemoizedGraphQuery<'_> {
    fn cached(
        &self,
        argv: &[String],
        cwd: &Path,
        run: impl Fn() -> io::Result<QueryResult>,
    ) -> io::Result<QueryResult> {
        let Some(wanted) = cache_key(argv) else {
            let result = run();
            if verb(argv) == Some(FETCH) {
                self.cache.borrow_mut().clear();
            }
            return result;
        };
        let hit = self
            .cache
            .borrow()
            .iter()
            .find(|entry| {
                let (key, dir) = (&entry.0, &entry.1);
                *key == wanted && dir == cwd
            })
            .map(|entry| {
                let result = &entry.2;
                result.clone()
            });
        if let Some(result) = hit {
            return Ok(result);
        }
        let result = run()?;
        if matches!(result.code, Some(0i32 | KEEP_GOING_PARTIAL)) {
            self.cache
                .borrow_mut()
                .push((wanted, cwd.to_path_buf(), result.clone()));
        }
        Ok(result)
    }
}

fn verb(argv: &[String]) -> Option<&str> {
    argv.iter()
        .skip(1)
        .map(String::as_str)
        .find(|arg| !arg.starts_with('-'))
}

fn cache_key(argv: &[String]) -> Option<Vec<String>> {
    if is_graph_query(argv) || is_main_graph_query(argv) {
        return Some(argv.to_vec());
    }
    if !argv.iter().any(|arg| arg == "--keep_going") {
        return None;
    }
    let mut key = Vec::with_capacity(argv.len());
    let mut keyed = false;
    for arg in argv {
        match arg.strip_prefix(QUERY_FILE) {
            Some(path) => {
                let expression = fs::read_to_string(path).ok()?;
                key.push(format!("{QUERY_FILE}{expression}"));
                keyed = true;
            }
            None => key.push(arg.clone()),
        }
    }
    keyed.then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::FakeQuery;
    use crate::resolve::rule_graph::QUERY_FLAGS;

    struct Failing;

    impl QueryRunner for Failing {
        fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
            Some(7)
        }

        fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(QueryResult {
                code: Some(0),
                stdout: b"info".to_vec(),
                stderr: Vec::new(),
            })
        }

        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Err(io::Error::other("launch failed"))
        }
    }

    fn graph_argv(startup: &[&str]) -> Vec<String> {
        let mut argv: Vec<String> = vec!["bazel".to_owned()];
        argv.extend(startup.iter().map(|item| (*item).to_owned()));
        argv.push("query".to_owned());
        argv.extend(QUERY_FLAGS.map(str::to_owned));
        argv.push("kind('rule', deps(//...))".to_owned());
        assert!(is_graph_query(&argv), "{argv:?}");
        argv
    }

    fn other_argv() -> Vec<String> {
        vec![
            "bazel".to_owned(),
            "query".to_owned(),
            "--".to_owned(),
            "//a:all".to_owned(),
        ]
    }

    #[test]
    fn repeated_graph_query_reaches_inner_once() {
        let fake = FakeQuery::new(vec![FakeQuery::ok("one")]);
        let memo = MemoizedGraphQuery::new(&fake);
        let argv = graph_argv(&[]);
        let first = memo.run_query(&argv, Path::new("/w")).unwrap();
        let second = memo.run_query(&argv, Path::new("/w")).unwrap();
        assert_eq!(first, second);
        assert_eq!(fake.calls().len(), 1);
    }

    #[test]
    fn a_repeated_main_graph_query_reaches_inner_once() {
        let fake = FakeQuery::new(vec![FakeQuery::ok("one"), FakeQuery::ok("two")]);
        let memo = MemoizedGraphQuery::new(&fake);
        let mut main = graph_argv(&[]);
        if let Some(last) = main.last_mut() {
            "kind('rule', //...)".clone_into(last);
        }
        let first = memo.run_query(&main, Path::new("/w")).unwrap();
        let second = memo.run_query(&main, Path::new("/w")).unwrap();
        assert_eq!(first, second);
        let full = memo.run_query(&graph_argv(&[]), Path::new("/w")).unwrap();
        assert_ne!(full, first, "the full graph is its own entry");
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn different_options_or_cwd_miss() {
        let fake = FakeQuery::new(vec![
            FakeQuery::ok("a"),
            FakeQuery::ok("b"),
            FakeQuery::ok("c"),
        ]);
        let memo = MemoizedGraphQuery::new(&fake);
        let _unused = memo.run_query(&graph_argv(&[]), Path::new("/w")).unwrap();
        drop(
            memo.run_query(&graph_argv(&["--x"]), Path::new("/w"))
                .unwrap(),
        );
        drop(memo.run_query(&graph_argv(&[]), Path::new("/v")).unwrap());
        assert_eq!(fake.calls().len(), 3);
    }

    fn file_argv(dir: &Path, name: &str, expression: &str) -> Vec<String> {
        let path = dir.join(name);
        fs::write(&path, expression).unwrap();
        vec![
            "bazel".to_owned(),
            "query".to_owned(),
            "--keep_going".to_owned(),
            format!("--query_file={}", path.display()),
        ]
    }

    #[test]
    fn keep_going_query_files_are_keyed_by_expression_not_path() {
        let scratch = dx_test_scratch::tempdir("dx-plan-");
        let fake = FakeQuery::new(vec![FakeQuery::ok("a"), FakeQuery::ok("b")]);
        let memo = MemoizedGraphQuery::new(&fake);
        let cwd = Path::new("/w");
        let one = memo.run_query(&file_argv(scratch.path(), "one", "//a"), cwd);
        let two = memo.run_query(&file_argv(scratch.path(), "two", "//a"), cwd);
        assert_eq!(one.unwrap(), two.unwrap());
        assert_eq!(fake.calls().len(), 1);
        let three = memo.run_query(&file_argv(scratch.path(), "three", "//b"), cwd);
        assert_eq!(three.unwrap(), FakeQuery::ok("b"));
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn other_queries_pass_through() {
        let fake = FakeQuery::new(vec![FakeQuery::ok("a"), FakeQuery::ok("b")]);
        let memo = MemoizedGraphQuery::new(&fake);
        let _unused = memo.run_query(&other_argv(), Path::new("/w")).unwrap();
        drop(memo.run_query(&other_argv(), Path::new("/w")).unwrap());
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn complete_and_keep_going_partial_results_are_cached_and_failures_are_not() {
        for (code, calls) in [(0i32, 1), (KEEP_GOING_PARTIAL, 1), (2i32, 2)] {
            let first = QueryResult {
                code: Some(code),
                stdout: Vec::new(),
                stderr: b"ERROR: boom".to_vec(),
            };
            let fake = FakeQuery::new(vec![first, FakeQuery::ok("fine")]);
            let memo = MemoizedGraphQuery::new(&fake);
            let argv = graph_argv(&[]);
            assert_eq!(
                memo.run_query(&argv, Path::new("/w")).unwrap().code,
                Some(code)
            );
            let _unused = memo.run_query(&argv, Path::new("/w")).unwrap();
            assert_eq!(fake.calls().len(), calls, "exit {code}");
        }
    }

    #[test]
    fn launch_errors_pass_through_and_delegation_is_exact() {
        let memo = MemoizedGraphQuery::new(&Failing);
        let _unused = memo
            .run_query(&graph_argv(&[]), Path::new("/w"))
            .unwrap_err();
        drop(
            memo.run_query(&graph_argv(&[]), Path::new("/w"))
                .unwrap_err(),
        );
        assert_eq!(memo.free_disk_bytes(Path::new("/w")), Some(7));
        let info = memo.run_info(&other_argv(), Path::new("/w")).unwrap();
        assert_eq!(info.stdout, b"info");
    }

    #[test]
    fn an_invalidation_or_a_fetch_forces_a_reload_and_other_commands_do_not() {
        let fetch: Vec<String> = [
            "bazel",
            "--output_base=/o",
            "fetch",
            "--keep_going",
            "--repo=@@r",
        ]
        .map(str::to_owned)
        .to_vec();
        let cases = [
            ("invalidate", None, b"b", 2),
            ("fetch", Some(fetch), b"b", 3),
            ("query", Some(other_argv()), b"a", 2),
        ];
        for (case, between, again, calls) in cases {
            let outputs = if between.is_some() {
                ["a", "between", "b"].as_slice()
            } else {
                ["a", "b"].as_slice()
            };
            let fake = FakeQuery::new(outputs.iter().map(|out| FakeQuery::ok(out)).collect());
            let memo = MemoizedGraphQuery::new(&fake);
            let argv = graph_argv(&[]);
            let _unused = memo.run_query(&argv, Path::new("/w")).unwrap();
            match between {
                Some(command) => drop(memo.run_query(&command, Path::new("/w")).unwrap()),
                None => memo.invalidate(),
            }
            let reloaded = memo.run_query(&argv, Path::new("/w")).unwrap();
            assert_eq!(reloaded.stdout, again, "{case}");
            assert_eq!(fake.calls().len(), calls, "{case}");
        }
    }
}
