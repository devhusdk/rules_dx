use core::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use dx_adopt::SourceTree;
use dx_testing::CommandExt as _;
use dx_testing::cli::graph_stdout;

use crate::resolve::{QueryResult, QueryRunner};
use std::fs;

struct Call {
    argv: Vec<String>,
    cwd: PathBuf,
    expression: String,
}

pub(crate) fn tree(root: &Path) -> SourceTree {
    SourceTree::changing(root)
}

pub(crate) struct FakeQuery {
    calls: RefCell<Vec<Call>>,
    info: Option<QueryResult>,
    info_calls: RefCell<Vec<Vec<String>>>,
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

    pub(crate) fn coloured(stderr: &str) -> String {
        stderr.replace("ERROR: ", "\r\u{1b}[31m\u{1b}[1mERROR: \u{1b}[0m")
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

    pub(crate) fn with_info(mut self, result: QueryResult) -> Self {
        self.info = Some(result);
        self
    }
}

impl QueryRunner for FakeQuery {
    fn fetch_registry_files(&self, urls: &[String]) -> Vec<Option<Vec<u8>>> {
        vec![None; urls.len()]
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
}

pub(crate) struct BazelPackages {
    expressions: RefCell<Vec<String>>,
    rules: Vec<(String, String)>,
}

impl BazelPackages {
    pub(crate) fn new(rules: &[String]) -> Self {
        let named = rules
            .iter()
            .map(|line| {
                let record: serde_json::Value =
                    serde_json::from_str(line).expect("graph rule line");
                let name = record["rule"]["name"]
                    .as_str()
                    .expect("graph rule name")
                    .to_owned();
                (name, line.clone())
            })
            .collect();
        Self {
            expressions: RefCell::new(Vec::new()),
            rules: named,
        }
    }

    pub(crate) fn expressions(&self) -> Vec<String> {
        self.expressions.borrow().clone()
    }

    fn in_package(&self, package: &str) -> Vec<&str> {
        self.rules
            .iter()
            .map(|(name, _)| name.as_str())
            .filter(|name| {
                name.rsplit_once(':')
                    .is_some_and(|(owner, _)| owner == package)
            })
            .collect()
    }

    fn matching(&self, pattern: &str) -> Vec<&str> {
        if let Some(prefix) = pattern.strip_suffix("...") {
            let prefix = prefix.trim_end_matches('/');
            return self
                .rules
                .iter()
                .map(|(name, _)| name.as_str())
                .filter(|name| {
                    name.rsplit_once(':').is_some_and(|(package, _)| {
                        package == prefix
                            || package
                                .strip_prefix(prefix)
                                .is_some_and(|rest| rest.starts_with('/'))
                    })
                })
                .collect();
        }
        let Some((package, target)) = pattern.rsplit_once(':') else {
            return Vec::new();
        };
        let mut named = self.in_package(package);
        named.retain(|name| name.rsplit_once(':').is_some_and(|(_, own)| own == target));
        if !named.is_empty() || !["all", "all-targets", "*"].contains(&target) {
            return named;
        }
        self.in_package(package)
    }
}

impl QueryRunner for BazelPackages {
    fn fetch_registry_files(&self, urls: &[String]) -> Vec<Option<Vec<u8>>> {
        vec![None; urls.len()]
    }
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }
    fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Ok(FakeQuery::failed("ERROR: no info in this fake"))
    }
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        let expression = argv.last().cloned().unwrap_or_default();
        let mut selected: Vec<&str> = expression
            .split(|ch: char| ch.is_whitespace() || "\"'(),+".contains(ch))
            .filter(|token| token.starts_with("//"))
            .flat_map(|pattern| self.matching(pattern))
            .collect();
        selected.sort_unstable();
        selected.dedup();
        let lines: Vec<String> = self
            .rules
            .iter()
            .filter(|(name, _)| selected.contains(&name.as_str()))
            .map(|(_, line)| line.clone())
            .collect();
        self.expressions.borrow_mut().push(expression);
        Ok(FakeQuery::graph(&lines))
    }
}

pub(crate) struct GitRunner;

impl QueryRunner for GitRunner {
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let out = Process::new(&argv[0])
            .args(&argv[1..])
            .current_dir(cwd)
            .env("GIT_CEILING_DIRECTORIES", cwd.parent().unwrap_or(cwd))
            .run_output()?;
        Ok(QueryResult {
            code: out.status.code(),
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::cli::graph_rule;

    #[test]
    fn bazel_packages_expands_patterns_the_way_bazel_does() {
        let packages = BazelPackages::new(&[
            graph_rule("//a:all", &[], &[]),
            graph_rule("//a:lib", &[], &[]),
            graph_rule("//a/b:lib", &[], &[]),
            graph_rule("//c:lib", &[], &[]),
        ]);
        let cases: [(&str, &[&str]); 6] = [
            ("//a:all", &["//a:all"]),
            ("//a:all-targets", &["//a:all", "//a:lib"]),
            ("//c:all", &["//c:lib"]),
            ("//c:*", &["//c:lib"]),
            ("//a/...", &["//a/b:lib", "//a:all", "//a:lib"]),
            ("//...", &["//a/b:lib", "//a:all", "//a:lib", "//c:lib"]),
        ];
        for (pattern, want) in cases {
            let mut got = packages.matching(pattern);
            got.sort_unstable();
            assert_eq!(got, want, "{pattern}");
        }
    }
}
