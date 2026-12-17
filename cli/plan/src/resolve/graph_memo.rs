use alloc::collections::BTreeSet;
use core::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::client_env::ClientEnv;
use super::rule_graph::{full_graph_argv, is_graph_query};
use super::types::KEEP_GOING_PARTIAL;
use super::{QueryResult, QueryRunner, SeedRepos, WatchMemo};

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
    fn effective_options(&self, argv: &[String], cwd: &Path) -> Option<dx_bep::ParsedOptions> {
        self.inner.effective_options(argv, cwd)
    }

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
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let Some(wanted) = cache_key(argv) else {
            return self.inner.run_query(argv, cwd);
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
        let result = self.inner.run_query(argv, cwd)?;
        if matches!(result.code, Some(0i32 | KEEP_GOING_PARTIAL)) {
            self.cache
                .borrow_mut()
                .push((wanted, cwd.to_path_buf(), result.clone()));
        }
        Ok(result)
    }

    #[inline]
    fn offer_graph(&self, graph: super::GraphLoader, repos: Option<SeedRepos>) {
        self.inner.offer_graph(graph, repos);
    }

    #[inline]
    fn served_graph(&self) -> Option<super::ServedGraph> {
        self.inner.served_graph()
    }

    #[inline]
    fn graph_timing(&self) -> Option<super::GraphTiming> {
        self.inner.graph_timing()
    }

    #[inline]
    fn watch_memo(&self) -> Option<&WatchMemo> {
        self.inner.watch_memo()
    }

    #[inline]
    fn client_env(&self) -> ClientEnv {
        self.inner.client_env()
    }

    #[inline]
    fn kept_graph_repos(&self, argv: &[String], cwd: &Path) -> Option<BTreeSet<String>> {
        self.inner.kept_graph_repos(argv, cwd)
    }
}

fn cache_key(argv: &[String]) -> Option<Vec<String>> {
    if is_graph_query(argv) || full_graph_argv(argv).is_some() {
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
    fn invalidate_forces_reload() {
        let fake = FakeQuery::new(vec![FakeQuery::ok("a"), FakeQuery::ok("b")]);
        let memo = MemoizedGraphQuery::new(&fake);
        let argv = graph_argv(&[]);
        let _unused = memo.run_query(&argv, Path::new("/w")).unwrap();
        memo.invalidate();
        let again = memo.run_query(&argv, Path::new("/w")).unwrap();
        assert_eq!(again.stdout, b"b");
        assert_eq!(fake.calls().len(), 2);
    }
}
