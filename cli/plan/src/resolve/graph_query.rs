use core::fmt;
use std::io;
use std::path::Path;

use super::rule_graph::{OFFLINE_FLAG, is_main_graph_query};
use super::{QueryResult, QueryRunner};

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
    fn inner(&self) -> Option<&dyn QueryRunner> {
        Some(self.inner)
    }

    #[inline]
    fn build_options(&self) -> &[String] {
        &self.build_options
    }

    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let stays_offline = argv.iter().filter(|arg| *arg == OFFLINE_FLAG).count() > 1;
        if is_main_graph_query(argv) && !stays_offline {
            let fetching: Vec<String> = argv
                .iter()
                .filter(|arg| *arg != OFFLINE_FLAG)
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
