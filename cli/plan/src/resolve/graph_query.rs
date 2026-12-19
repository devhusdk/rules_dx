use core::fmt;
use std::io::{self, Write as _};
use std::path::Path;

use super::rule_graph::{
    ModuleReads, NO_REMOTE_REPOS, complete, is_graph_query, is_main_graph_query, loads_query,
    main_packages_argv, packages_argv,
};
use super::{QueryResult, QueryRunner};
use dx_source_stamp::QueryMemo;

pub struct LazyGraphQuery<'runner> {
    build_options: Vec<String>,
    inner: &'runner dyn QueryRunner,
    modules: ModuleReads,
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
            modules: ModuleReads::default(),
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
        if is_main_graph_query(argv) || is_graph_query(argv) {
            return None;
        }
        self.inner.memo_argv(argv)
    }

    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if is_main_graph_query(argv) {
            return self.load_main_packages(argv, cwd);
        }
        if !is_graph_query(argv) {
            let result = self.inner.run_query(argv, cwd)?;
            self.modules.keep(argv, cwd, &result);
            return Ok(result);
        }
        if let Some(main) = main_packages_argv(argv) {
            drop(self.load_main_packages(&main, cwd)?);
        }
        let reads = self.modules.drain();
        let first = match argv.last().and_then(|expression| roots_of(expression)) {
            Some(roots) => self.with_loads(argv, cwd, roots)?,
            None => self.inner.run_query(argv, cwd)?,
        };
        complete(self.inner, &reads, argv, &self.build_options, cwd, first)
    }
}

impl LazyGraphQuery<'_> {
    fn load_main_packages(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let fetching: Vec<String> = argv
            .iter()
            .filter(|arg| *arg != "--repository_disable_download")
            .cloned()
            .collect();
        self.inner.run_query(&fetching, cwd)
    }

    fn with_loads(&self, argv: &[String], cwd: &Path, roots: &str) -> io::Result<QueryResult> {
        let graph = query_file(&loads_query(&format!("deps({roots})")))?;
        let mut query = packages_argv(argv, graph.path());
        query.extend(NO_REMOTE_REPOS.map(str::to_owned));
        self.inner.run_query(&query, cwd)
    }
}

fn query_file(expression: &str) -> io::Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(expression.as_bytes())?;
    Ok(file)
}

fn roots_of(expression: &str) -> Option<&str> {
    expression
        .strip_prefix("kind('rule', deps(")?
        .strip_suffix("))")
}

#[cfg(test)]
#[path = "graph_query_tests.rs"]
mod tests;
