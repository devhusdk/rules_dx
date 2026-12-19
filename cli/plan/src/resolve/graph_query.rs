use core::fmt;
use std::io;
use std::path::Path;

use super::rule_graph::is_main_graph_query;
use super::{QueryResult, QueryRunner};
use dx_source_stamp::QueryMemo;

pub struct LazyGraphQuery<'runner> {
    build_options: Vec<String>,
    inner: &'runner dyn QueryRunner,
}

impl fmt::Debug for LazyGraphQuery<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LazyGraphQuery").finish_non_exhaustive()
    }
}

impl<'runner> LazyGraphQuery<'runner> {
    #[inline]
    #[must_use]
    pub fn new(inner: &'runner dyn QueryRunner) -> Self {
        LazyGraphQuery {
            build_options: Vec::new(),
            inner,
        }
    }

    #[must_use]
    pub(crate) fn with_build_options(self, build_options: Vec<String>) -> Self {
        Self {
            build_options,
            ..self
        }
    }
}

impl QueryRunner for LazyGraphQuery<'_> {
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
        &self.build_options
    }

    #[inline]
    fn query_memo(&self) -> Option<&QueryMemo> {
        self.inner.query_memo()
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }

    #[inline]
    fn memo_argv(&self, argv: &[String]) -> Option<Vec<String>> {
        if is_main_graph_query(argv) {
            return None;
        }
        self.inner.memo_argv(argv)
    }

    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if is_main_graph_query(argv) {
            let fetching: Vec<String> = argv
                .iter()
                .filter(|arg| *arg != "--repository_disable_download")
                .cloned()
                .collect();
            return self.inner.run_query(&fetching, cwd);
        }
        self.inner.run_query(argv, cwd)
    }
}

#[cfg(test)]
#[path = "graph_query_tests.rs"]
mod tests;
