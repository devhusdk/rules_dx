use core::fmt;
use std::io;
use std::path::Path;

use super::selection::repository_options;
use super::{CachedInfo, PersistentGraphQuery, QueryResult, QueryRunner};

const GRAPH_VERBS: [&str; 3] = ["query", "cquery", "aquery"];

/// Repository options query.
pub struct RepositoryOptionsQuery<'runner> {
    inner: &'runner dyn QueryRunner,
    options: Vec<String>,
}

impl fmt::Debug for RepositoryOptionsQuery<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RepositoryOptionsQuery")
            .finish_non_exhaustive()
    }
}

impl<'runner> RepositoryOptionsQuery<'runner> {
    /// Argv.
    #[must_use]
    #[inline]
    pub fn argv(&self, argv: &[String]) -> Vec<String> {
        with_repository_options(argv, &self.options)
    }
    /// New.
    #[must_use]
    #[inline]
    pub fn new(inner: &'runner dyn QueryRunner, bazel_options: &[String]) -> Self {
        RepositoryOptionsQuery {
            inner,
            options: repository_options(bazel_options),
        }
    }
}

impl QueryRunner for RepositoryOptionsQuery<'_> {
    #[inline]
    fn fetch_registry_file(&self, url: &str) -> Option<Vec<u8>> {
        self.inner.fetch_registry_file(url)
    }

    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }
    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_query(&self.argv(argv), cwd)
    }
}

/// With repository options.
#[must_use]
#[inline]
pub fn with_repository_options(argv: &[String], options: &[String]) -> Vec<String> {
    let found = argv
        .iter()
        .enumerate()
        .skip(1)
        .find(|entry| !entry.1.starts_with('-'))
        .map(|(index, arg)| (index, arg.as_str()));
    let Some((index, verb)) = found else {
        return argv.to_vec();
    };
    let present: Vec<String> = argv
        .iter()
        .skip(index.saturating_add(1))
        .take_while(|arg| *arg != "--")
        .cloned()
        .collect();
    if !GRAPH_VERBS.contains(&verb) || options.is_empty() || repository_options(&present) == options
    {
        return argv.to_vec();
    }
    argv.iter()
        .take(index.saturating_add(1))
        .chain(options)
        .chain(argv.iter().skip(index.saturating_add(1)))
        .cloned()
        .collect()
}

/// Runs `f` with the dx query stack over `base`; the options layer sits above the graph cache so its key sees them.
#[inline]
pub fn with_analysis_query<R, Body    bazel_options: &[String],
    body: Body,
) -> R where Body: FnOnce(&dyn QueryR where Body: FnOnce(&dyn QueryRunner) -> Runner) -> R {
    let info = CachedInfo::new(base);
    let graph = PersistentGraphQuery::new(&info);
    body(&RepositoryOptionsQuery::new(&graph, bazel_options))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::FakeQuery;
    use dx_testing::cli::strings;

    const USER: [&str; 6] = [
        "--lockfile_mode=error",
        "--config=ci",
        "--jobs=2",
        "--repo_env",
        "A=1",
        "--keep_going",
    ];

    #[test]
    fn graph_verbs_gain_the_repository_options_after_the_verb() {
        let options = repository_options(&strings(&USER));
        assert_eq!(
            options,
            strings(&["--lockfile_mode=error", "--repo_env", "A=1"])
        );
        for verb in GRAPH_VERBS {
            let argv = strings(&[
                "bazel",
                "--output_base=/o",
                verb,
                "--keep_going",
                "--",
                "//a",
            ]);
            assert_eq!(
                with_repository_options(&argv, &options),
                strings(&[
                    "bazel",
                    "--output_base=/o",
                    verb,
                    "--lockfile_mode=error",
                    "--repo_env",
                    "A=1",
                    "--keep_going",
                    "--",
                    "//a",
                ])
            );
        }
    }

    #[test]
    fn argv_that_already_agrees_and_other_verbs_are_unchanged() {
        let options = strings(&["--lockfile_mode=error"]);
        for argv in [
            strings(&["bazel", "query", "--lockfile_mode=error", "--", "//a"]),
            strings(&["bazel", "info", "output_base"]),
            strings(&["bazel", "--output_base=/o"]),
        ] {
            assert_eq!(with_repository_options(&argv, &options), argv);
        }
        let argv = strings(&["bazel", "query", "--", "//a"]);
        assert_eq!(with_repository_options(&argv, &[]), argv);
    }

    #[test]
    fn runner_forwards_queries_with_options_and_info_as_is() {
        let fake = FakeQuery::new(vec![FakeQuery::ok("q"), FakeQuery::ok("i")]);
        let runner = RepositoryOptionsQuery::new(&fake, &strings(&USER));
        drop(
            runner
                .run_query(&strings(&["bazel", "query", "--", "//a"]), Path::new("/w"))
                .expect("query"),
        );
        drop(
            runner
                .run_info(&strings(&["bazel", "info", "output_base"]), Path::new("/w"))
                .expect("info"),
        );
        let argvs: Vec<Vec<String>> = fake.calls().into_iter().map(|(argv, _)| argv).collect();
        assert_eq!(
            argvs,
            vec![
                strings(&[
                    "bazel",
                    "query",
                    "--lockfile_mode=error",
                    "--repo_env",
                    "A=1",
                    "--",
                    "//a",
                ]),
                strings(&["bazel", "info", "output_base"]),
            ]
        );
    }

    #[test]
    fn the_analysis_stack_caches_per_repository_options() {
        let scratch = dx_test_scratch::scratch("dx-resolve-analysis-stack-").unwrap();
        let root = scratch.path();
        dx_test_scratch::write(root, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        let argv = super::super::rule_graph::query_argv(root, &[]);
        let fake = FakeQuery::new(vec![
            FakeQuery::ok("one\n"),
            FakeQuery::ok("two\n"),
            FakeQuery::ok("three\n"),
        ]);
        let run = |options: &[&str]| {
            with_analysis_query(&fake, &strings(options), |runner| {
                runner.run_query(&argv, root).unwrap().stdout
            })
        };
        assert_eq!(run(&["--package_path=a"]), b"one\n");
        assert_eq!(run(&["--package_path=a"]), b"one\n");
        assert_eq!(fake.calls().len(), 1, "same options reuse the cached graph");
        assert_eq!(run(&["--package_path=b"]), b"two\n");
        assert_eq!(fake.calls().len(), 2, "other options get their own graph");
    }
}
