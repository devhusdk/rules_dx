use core::cell::OnceCell;
use core::fmt;
use std::io;
use std::path::Path;

use super::selection::fetch_options;
use super::{CachedInfo, PersistentGraphQuery, QueryResult, QueryRunner, SeedRepos};
use crate::args::BuildMode;
use crate::args::parser::OFFLINE_OPTION;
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
    fn offer_graph(&self, graph: Vec<u8>, repos: Option<SeedRepos>) {
        self.inner.offer_graph(graph, repos);
    }

    #[inline]
    fn served_graph(&self) -> Option<Vec<u8>> {
        self.inner.served_graph()
    }

    #[inline]
    fn graph_timing(&self) -> Option<super::GraphTiming> {
        self.inner.graph_timing()
    }
}

pub struct OfflineQueryCaches<'runner> {
    inner: &'runner dyn QueryRunner,
    options: OnceCell<Vec<String>>,
}

impl fmt::Debug for OfflineQueryCaches<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OfflineQueryCaches").finish_non_exhaustive()
    }
}

impl<'runner> OfflineQueryCaches<'runner> {
    #[must_use]
    #[inline]
    pub fn new(inner: &'runner dyn QueryRunner) -> Self {
        OfflineQueryCaches {
            inner,
            options: OnceCell::new(),
        }
    }

    fn options(&self, head: &[String], options: &[String], cwd: &Path) -> &[String] {
        self.options.get_or_init(|| {
            let policy = dx_process::rc::current();
            let value = |flag: &str| policy.option_value("query", options, flag);
            let download_cache = value("--repository_cache");
            if download_cache.as_deref() == Some("") {
                return Vec::new();
            }
            let off = "--repository_cache=".to_owned();
            if value("--repo_contents_cache").is_some() {
                return vec![off];
            }
            let mut info = head.to_vec();
            info.push("info".to_owned());
            info.extend(download_cache.map(|path| format!("--repository_cache={path}")));
            info.push("repository_cache".to_owned());
            self.inner
                .run_info(&info, cwd)
                .ok()
                .filter(|result| result.code == Some(0i32))
                .and_then(|result| String::from_utf8(result.stdout).ok())
                .map(|text| Path::new(text.trim()).join("contents"))
                .filter(|contents| contents.is_absolute())
                .map(|contents| vec![off, format!("--repo_contents_cache={}", contents.display())])
                .unwrap_or_default()
        })
    }
}

impl QueryRunner for OfflineQueryCaches<'_> {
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
        let Some(verb) = argv
            .iter()
            .skip(1)
            .position(|arg| !arg.starts_with('-'))
            .map(|index| index.saturating_add(1))
            .filter(|index| argv[*index] == "query")
        else {
            return self.inner.run_query(argv, cwd);
        };
        let (head, rest) = argv.split_at(verb.saturating_add(1));
        let options: Vec<String> = rest
            .iter()
            .take_while(|arg| *arg != "--")
            .cloned()
            .collect();
        if !options.iter().any(|option| option == OFFLINE_OPTION) {
            return self.inner.run_query(argv, cwd);
        }
        let caches = self.options(&head[..verb], &options, cwd);
        let offline: Vec<String> = head
            .iter()
            .chain(rest.iter().take(options.len()))
            .chain(caches)
            .chain(rest.iter().skip(options.len()))
            .cloned()
            .collect();
        self.inner.run_query(&offline, cwd)
    }

    #[inline]
    fn offer_graph(&self, graph: Vec<u8>, repos: Option<SeedRepos>) {
        self.inner.offer_graph(graph, repos);
    }

    #[inline]
    fn served_graph(&self) -> Option<Vec<u8>> {
        self.inner.served_graph()
    }

    #[inline]
    fn graph_timing(&self) -> Option<super::GraphTiming> {
        self.inner.graph_timing()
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
    let offline = OfflineQueryCaches::new(&info);
    let graph = PersistentGraphQuery::new(&offline)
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
                    "--config=ci",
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
    fn offline_queries_skip_the_download_cache_and_keep_the_contents_cache() {
        let info = |answer: &str| Some(FakeQuery::ok(answer));
        let cases: [(&[&str], Option<QueryResult>, &[&str], &[&str]); 5] = [
            (
                &[],
                info("/r\n"),
                &["info", "repository_cache"],
                &["--repository_cache=", "--repo_contents_cache=/r/contents"],
            ),
            (
                &["--repository_cache=/d"],
                info("/d\n"),
                &["info", "--repository_cache=/d", "repository_cache"],
                &["--repository_cache=", "--repo_contents_cache=/d/contents"],
            ),
            (
                &["--repo_contents_cache=/c"],
                None,
                &[],
                &["--repository_cache="],
            ),
            (&["--repository_cache="], None, &[], &[]),
            (
                &[],
                Some(FakeQuery::failed("no server")),
                &["info", "repository_cache"],
                &[],
            ),
        ];
        for (user, answer, asked, added) in cases {
            let mut outputs: Vec<QueryResult> = answer.into_iter().collect();
            outputs.extend([FakeQuery::ok(""), FakeQuery::ok("")]);
            let fake = FakeQuery::new(outputs);
            let runner = OfflineQueryCaches::new(&fake);
            let mut options = strings(&["--keep_going", OFFLINE_OPTION]);
            options.extend(strings(user));
            let argv = |expression: &str| {
                let mut argv = strings(&["bazel", "--output_base=/o", "query"]);
                argv.extend(options.iter().cloned());
                argv.extend(strings(&["--", expression]));
                argv
            };
            for expression in ["//a", "//b"] {
                drop(
                    runner
                        .run_query(&argv(expression), Path::new("/w"))
                        .expect("query"),
                );
            }
            let calls: Vec<Vec<String>> = fake.calls().into_iter().map(|(argv, _)| argv).collect();
            let (infos, queries) = calls.split_at(usize::from(!asked.is_empty()));
            let mut want_info = strings(&["bazel", "--output_base=/o"]);
            want_info.extend(strings(asked));
            for info in infos {
                assert_eq!(*info, want_info, "{user:?}");
            }
            for (query, expression) in queries.iter().zip(["//a", "//b"]) {
                let mut want = strings(&["bazel", "--output_base=/o", "query"]);
                want.extend(options.iter().cloned());
                want.extend(strings(added));
                want.extend(strings(&["--", expression]));
                assert_eq!(*query, want, "{user:?}");
            }
            assert_eq!(queries.len(), 2, "{user:?} {calls:?}");
        }
    }

    #[test]
    fn online_queries_and_other_verbs_keep_the_download_cache() {
        let fake = FakeQuery::new(vec![
            FakeQuery::ok(""),
            FakeQuery::ok(""),
            FakeQuery::ok(""),
        ]);
        let runner = OfflineQueryCaches::new(&fake);
        let argvs = [
            strings(&["bazel", "query", "--keep_going", "--", "//a"]),
            strings(&["bazel", "cquery", OFFLINE_OPTION, "--", "//a"]),
            strings(&["bazel", "query", "--", OFFLINE_OPTION]),
        ];
        for argv in &argvs {
            drop(runner.run_query(argv, Path::new("/w")).expect("query"));
        }
        let calls: Vec<Vec<String>> = fake.calls().into_iter().map(|(argv, _)| argv).collect();
        assert_eq!(calls, argvs);
    }

    #[test]
    fn the_analysis_stack_caches_per_repository_options() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-analysis-stack-");
        let root = scratch.path();
        dx_test_scratch::write(root, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        let argv = super::super::rule_graph::query_argv(root, &[]);
        let fake = FakeQuery::new(vec![
            FakeQuery::ok("/r\n"),
            FakeQuery::ok("one\n"),
            FakeQuery::ok("/r\n"),
            FakeQuery::ok("two\n"),
        ]);
        let run = |options: &[&str]| {
            with_analysis_query(&fake, &strings(options), BuildMode::Dev, |runner| {
                runner.run_query(&argv, root).unwrap().stdout
            })
        };
        assert_eq!(run(&["--package_path=a"]), b"one\n");
        assert_eq!(run(&["--package_path=a"]), b"one\n");
        assert_eq!(
            fake.verbs(),
            ["", "query"],
            "same options reuse the cached graph"
        );
        assert_eq!(run(&["--package_path=b"]), b"two\n");
        assert_eq!(
            fake.verbs(),
            ["", "query", "", "query"],
            "other options get their own graph"
        );
    }
}
