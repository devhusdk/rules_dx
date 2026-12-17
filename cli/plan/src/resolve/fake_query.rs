use alloc::collections::BTreeSet;
use core::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};

use dx_testing::cli::graph_stdout;

use crate::resolve::{QueryResult, QueryRunner};
use std::fs;

struct Call {
    argv: Vec<String>,
    cwd: PathBuf,
    expression: String,
}

pub(crate) struct FakeQuery {
    calls: RefCell<Vec<Call>>,
    info: Option<QueryResult>,
    info_calls: RefCell<Vec<Vec<String>>>,
    kept: Option<BTreeSet<String>>,
    _output_base: Option<dx_test_scratch::TempDir>,
    outputs: RefCell<Vec<QueryResult>>,
}

impl FakeQuery {
    pub(crate) fn calls(&self) -> Vec<(Vec<String>, PathBuf)> {
        self.calls
            .borrow()
            .iter()
            .map(|call| (call.argv.clone(), call.cwd.clone()))
            .collect()
    }

    pub(crate) fn expressions(&self) -> Vec<String> {
        self.calls
            .borrow()
            .iter()
            .map(|call| call.expression.clone())
            .collect()
    }

    pub(crate) fn failed(stderr: &str) -> QueryResult {
        QueryResult {
            code: Some(2),
            stdout: Vec::new(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    pub(crate) fn graph(lines: &[String]) -> QueryResult {
        Self::ok(&graph_stdout(lines))
    }

    pub(crate) fn info_calls(&self) -> Vec<Vec<String>> {
        self.info_calls.borrow().clone()
    }

    pub(crate) fn new(outputs: Vec<QueryResult>) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            info: None,
            info_calls: RefCell::new(Vec::new()),
            kept: None,
            _output_base: None,
            outputs: RefCell::new(outputs),
        }
    }

    pub(crate) fn ok(lines: &str) -> QueryResult {
        Self::raw(lines.as_bytes().to_vec())
    }

    pub(crate) fn raw(stdout: Vec<u8>) -> QueryResult {
        QueryResult {
            code: Some(0),
            stdout,
            stderr: Vec::new(),
        }
    }

    pub(crate) fn holding(self, repos: &[&str]) -> Self {
        let base = dx_test_scratch::tempdir("dx-fake-output-base-");
        for repo in repos {
            dx_test_scratch::write(
                &base.path().join("external"),
                &format!("@{repo}.marker"),
                "abc\n",
            )
            .expect("write fake repo marker");
        }
        let info = Self::ok(&format!("{}\n", base.path().display()));
        Self {
            _output_base: Some(base),
            kept: Some(BTreeSet::new()),
            ..self.with_info(info)
        }
    }

    pub(crate) fn keeping(mut self, repos: &[&str]) -> Self {
        self.kept = Some(repos.iter().map(|repo| (*repo).to_owned()).collect());
        self
    }

    pub(crate) fn with_info(mut self, result: QueryResult) -> Self {
        self.info = Some(result);
        self
    }

    pub(crate) fn verbs(&self) -> Vec<String> {
        self.calls
            .borrow()
            .iter()
            .map(|call| {
                call.argv
                    .iter()
                    .find(|arg| *arg == "query" || *arg == "cquery")
                    .cloned()
                    .unwrap_or_default()
            })
            .collect()
    }
}

impl QueryRunner for FakeQuery {
    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }
    fn run_info(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.info_calls.borrow_mut().push(argv.to_vec());
        Ok(self
            .info
            .as_ref()
            .map_or_else(|| Self::failed("ERROR: no info scripted"), Clone::clone))
    }
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let expression = match argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--query_file="))
        {
            Some(path) => fs::read_to_string(path)?,
            None => argv.last().cloned().unwrap_or_default(),
        };
        self.calls.borrow_mut().push(Call {
            argv: argv.to_vec(),
            cwd: cwd.to_path_buf(),
            expression,
        });
        Ok(self.outputs.borrow_mut().remove(0))
    }
    fn kept_graph_repos(&self, _argv: &[String], _cwd: &Path) -> Option<BTreeSet<String>> {
        self.kept.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::slice;
    use dx_testing::cli::{graph_rule, strings};

    #[test]
    fn results_replay_in_queue_order() {
        let query = FakeQuery::new(vec![FakeQuery::ok("first"), FakeQuery::ok("second")]);
        let first = query
            .run_query(&strings(&["a"]), Path::new("/w"))
            .expect("first");
        let second = query
            .run_query(&strings(&["b"]), Path::new("/w"))
            .expect("second");
        assert_eq!(first.stdout, b"first");
        assert_eq!(second.stdout, b"second");
    }

    #[test]
    #[should_panic(expected = "")]
    fn empty_queue_panics() {
        let query = FakeQuery::new(Vec::new());
        drop(query.run_query(&strings(&["a"]), Path::new("/w")));
    }

    #[test]
    fn calls_record_argv_and_cwd() {
        let query = FakeQuery::new(vec![FakeQuery::ok("")]);
        drop(
            query
                .run_query(&strings(&["query", "//..."]), Path::new("/work"))
                .expect("query"),
        );
        assert_eq!(
            query.calls(),
            vec![(strings(&["query", "//..."]), PathBuf::from("/work"))]
        );
    }

    #[test]
    fn expression_comes_from_query_file_or_last_argv() {
        let scratch = dx_test_scratch::tempdir("dx-fake-query-expr-");
        let file = scratch.path().join("q.txt");
        fs::write(&file, "deps(//a)").expect("query file");
        let query = FakeQuery::new(vec![FakeQuery::ok(""), FakeQuery::ok("")]);
        let from_file = vec![
            "query".to_owned(),
            format!("--query_file={}", file.display()),
        ];
        drop(query.run_query(&from_file, scratch.path()).expect("file"));
        drop(
            query
                .run_query(&strings(&["cquery", "//b"]), scratch.path())
                .expect("argv"),
        );
        assert_eq!(query.expressions(), strings(&["deps(//a)", "//b"]));
        assert_eq!(query.verbs(), strings(&["query", "cquery"]));
    }

    #[test]
    fn missing_query_file_is_an_io_error() {
        let query = FakeQuery::new(vec![FakeQuery::ok("")]);
        let argv = strings(&["query", "--query_file=/dx/no/such/query/file"]);
        drop(
            query
                .run_query(&argv, Path::new("/w"))
                .expect_err("missing query file"),
        );
        assert_eq!(query.calls(), Vec::<(Vec<String>, PathBuf)>::new());
    }

    #[test]
    fn result_constructors_set_codes_and_streams() {
        let ok = FakeQuery::ok("out");
        assert_eq!(
            (ok.code, ok.stdout, ok.stderr),
            (Some(0i32), b"out".to_vec(), Vec::new())
        );
        let failed = FakeQuery::failed("err");
        assert_eq!(
            (failed.code, failed.stdout, failed.stderr),
            (Some(2i32), Vec::new(), b"err".to_vec())
        );
        let raw = FakeQuery::raw(vec![0xff]);
        assert_eq!((raw.code, raw.stdout), (Some(0i32), vec![0xff]));
        let rule = graph_rule("//a:a", &[], &[]);
        let graph = FakeQuery::graph(slice::from_ref(&rule));
        assert_eq!(graph.stdout, format!("{rule}\n").into_bytes());
    }
}
