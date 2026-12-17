use core::fmt;
use std::io;
use std::path::Path;

use super::client_env::ClientEnv;
use super::selection::fetch_options;
use alloc::collections::BTreeSet;

use super::{CachedInfo, PersistentGraphQuery, QueryResult, QueryRunner, SeedRepos, WatchMemo};
use crate::args::BuildMode;
use crate::plan;

const REPOSITORY_VERBS: [&str; 4] = ["query", "cquery", "aquery", "mod"];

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
    #[must_use]
    #[inline]
    pub fn argv(&self, argv: &[String]) -> Vec<String> {
        with_repository_options(argv, &self.options)
    }
    #[must_use]
    #[inline]
    pub fn new(inner: &'runner dyn QueryRunner, bazel_options: &[String]) -> Self {
        RepositoryOptionsQuery {
            inner,
            options: fetch_options(bazel_options),
        }
    }
}

impl QueryRunner for RepositoryOptionsQuery<'_> {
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
        self.inner.run_query(&self.argv(argv), cwd)
    }

    #[inline]
    fn run_query_added(
        &self,
        argv: &[String],
        cwd: &Path,
    ) -> io::Result<(QueryResult, Option<String>)> {
        self.inner.run_query_added(&self.argv(argv), cwd)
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
        self.inner.kept_graph_repos(&self.argv(argv), cwd)
    }
}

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
    if !REPOSITORY_VERBS.contains(&verb) || options.is_empty() || fetch_options(&present) == options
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

#[inline]
pub fn with_analysis_query<R, Body>(
    base: &dyn QueryRunner,
    bazel_options: &[String],
    build_mode: BuildMode,
    body: Body,
) -> R
where
    Body: FnOnce(&dyn QueryRunner) -> R,
{
    let info = CachedInfo::new(base);
    let graph = PersistentGraphQuery::new(&info)
        .with_build_options(plan::build_mode_options(Some(build_mode), bazel_options));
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
    fn repository_verbs_gain_the_fetch_options_after_the_verb() {
        let options = fetch_options(&strings(&USER));
        assert_eq!(
            options,
            strings(&["--lockfile_mode=error", "--config=ci", "--repo_env", "A=1"])
        );
        for verb in REPOSITORY_VERBS {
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
                    "--config=ci",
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
    fn module_commands_resolve_with_the_options_the_graph_query_uses() {
        let fake = FakeQuery::new(vec![FakeQuery::ok("{}"), FakeQuery::ok("")]);
        let runner = RepositoryOptionsQuery::new(&fake, &strings(&USER));
        let graph = strings(&["bazel", "query", "--", "//a"]);
        let mapping = strings(&["bazel", "mod", "dump_repo_mapping", ""]);
        for argv in [&mapping, &graph] {
            drop(runner.run_query(argv, Path::new("/w")).expect("ran"));
        }
        let options = |argv: &[String]| {
            let at = argv.iter().skip(1).position(|arg| !arg.starts_with('-'));
            fetch_options(&argv[at.map_or(argv.len(), |at| at + 2)..])
        };
        let calls = fake.calls();
        assert_eq!(options(&calls[0].0), options(&calls[1].0));
        assert_eq!(options(&calls[0].0), fetch_options(&strings(&USER)));
        assert!(calls[0].0.ends_with(&strings(&["dump_repo_mapping", ""])));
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
        let fake = FakeQuery::new(vec![FakeQuery::ok("q")]).with_info(FakeQuery::ok("i"));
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
            vec![strings(&[
                "bazel",
                "query",
                "--lockfile_mode=error",
                "--config=ci",
                "--repo_env",
                "A=1",
                "--",
                "//a",
            ])]
        );
        assert_eq!(
            fake.info_calls(),
            vec![strings(&["bazel", "info", "output_base"])]
        );
    }

    #[test]
    fn the_analysis_stack_caches_per_repository_options() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-analysis-stack-");
        let root = scratch.path();
        dx_test_scratch::write(root, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        let argv = super::super::rule_graph::query_argv(root, &[]);
        let fake = FakeQuery::new(vec![
            FakeQuery::ok("one\n"),
            FakeQuery::ok("two\n"),
            FakeQuery::ok("three\n"),
        ]);
        let run = |options: &[&str]| {
            with_analysis_query(&fake, &strings(options), BuildMode::Dev, |runner| {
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
