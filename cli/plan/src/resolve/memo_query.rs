use core::fmt;
use std::io;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{QueryResult, QueryRunner, ResolveError};
use dx_source_stamp::{Answer, QueryMemo};

const QUERY: &str = "query";

const QUERY_FILE: &str = "--query_file=";

pub(crate) struct Answered<T> {
    pub(crate) complete: bool,
    pub(crate) value: T,
}

impl<T: Serialize + DeserializeOwned> Answer for Answered<T> {
    fn kept(&self) -> Option<Vec<u8>> {
        self.complete
            .then(|| serde_json::to_vec(&self.value).ok())
            .flatten()
    }

    fn recorded(kept: &[u8]) -> Option<Self> {
        serde_json::from_slice(kept).ok().map(|value| Self {
            complete: true,
            value,
        })
    }
}

pub struct MemoQuery<'runner> {
    inner: &'runner dyn QueryRunner,
    memo: QueryMemo,
}

impl fmt::Debug for MemoQuery<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoQuery").finish_non_exhaustive()
    }
}

impl<'runner> MemoQuery<'runner> {
    #[inline]
    #[must_use]
    pub const fn new(inner: &'runner dyn QueryRunner, memo: QueryMemo) -> Self {
        Self { inner, memo }
    }
}

impl QueryRunner for MemoQuery<'_> {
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
    fn memo_argv(&self, argv: &[String]) -> Option<Vec<String>> {
        Some(argv.to_vec())
    }

    #[inline]
    fn query_memo(&self) -> Option<&QueryMemo> {
        Some(&self.memo)
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }

    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_query(argv, cwd)
    }
}

pub(crate) fn remembered<T: Serialize + DeserializeOwned>(
    runner: &dyn QueryRunner,
    argv: &[String],
    cwd: &Path,
    (file, expression): (&Path, &str),
    run: impl FnOnce() -> Result<Answered<T>, ResolveError>,
) -> Result<Answered<T>, ResolveError> {
    let Some(memo) = runner.query_memo().filter(|memo| memo.workspace() == cwd) else {
        return run();
    };
    let Some(sent) = runner.memo_argv(argv) else {
        return run();
    };
    let Some(verb) = sent.iter().skip(1).position(|arg| !arg.starts_with('-')) else {
        return run();
    };
    if sent.get(verb.saturating_add(1)).map(String::as_str) != Some(QUERY) {
        return run();
    }
    let path = format!("{QUERY_FILE}{}", file.display());
    let key: Vec<String> = sent
        .iter()
        .map(|arg| {
            if *arg == path {
                format!("{QUERY_FILE}{expression}")
            } else {
                arg.clone()
            }
        })
        .collect();
    let startup = key.get(1..verb.saturating_add(1)).unwrap_or_default();
    let options: Vec<String> = key
        .iter()
        .skip(verb.saturating_add(2))
        .take_while(|arg| *arg != "--")
        .cloned()
        .collect();
    memo.query(&key, &options, startup, run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::query::remembered_partial_query_file;
    use crate::resolve::{FakeQuery, MemoizedGraphQuery, RepositoryOptionsQuery, parse_owners};
    use dx_test_scratch::write_settled;
    use dx_testing::cli::strings;

    fn workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-memo-query-");
        write_settled(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write_settled(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
        scratch
    }

    fn partial() -> QueryResult {
        QueryResult {
            code: Some(3i32),
            ..FakeQuery::ok("//pkg:half\n")
        }
    }

    fn ask(
        runner: &dyn QueryRunner,
        root: &Path,
        expression: &str,
        flags: &[&str],
    ) -> Result<Vec<String>, ResolveError> {
        remembered_partial_query_file(expression, flags, "labels", root, runner, &[], |stdout| {
            parse_owners(stdout, "labels")
        })
        .map(|answer| answer.value)
    }

    fn answer(fake: &FakeQuery, root: &Path, expression: &str, flags: &[&str]) -> Vec<String> {
        let memo = MemoQuery::new(fake, QueryMemo::new(root, Vec::new()));
        ask(&memo, root, expression, flags).unwrap_or_default()
    }

    #[test]
    fn a_new_process_reuses_an_answer_until_a_file_an_option_or_the_expression_changes() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![
            FakeQuery::ok("//pkg:a\n"),
            FakeQuery::ok("//pkg:b\n"),
            FakeQuery::ok("//pkg:c\n"),
            FakeQuery::ok("//pkg:d\n"),
        ]);
        assert_eq!(answer(&fake, root, "//pkg/...", &[]), ["//pkg:a"]);
        assert_eq!(answer(&fake, root, "//pkg/...", &[]), ["//pkg:a"]);
        assert_eq!(fake.calls().len(), 1);
        assert_eq!(answer(&fake, root, "//pkg/...", &["--jobs=2"]), ["//pkg:b"]);
        assert_eq!(answer(&fake, root, "//pkg:all", &[]), ["//pkg:c"]);
        write_settled(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
        assert_eq!(answer(&fake, root, "//pkg/...", &[]), ["//pkg:d"]);
        assert_eq!(fake.calls().len(), 4);
    }

    #[test]
    fn only_a_complete_answer_is_kept() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![
            partial(),
            FakeQuery::failed("ERROR: no such package"),
            FakeQuery::ok("//pkg:a\n"),
        ]);
        for _ in 0..4 {
            drop(answer(&fake, root, "//pkg/...", &[]));
        }
        assert_eq!(fake.calls().len(), 3);
        assert_eq!(answer(&fake, root, "//pkg/...", &[]), ["//pkg:a"]);
    }

    #[test]
    fn the_options_a_runner_adds_are_keyed() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![FakeQuery::ok("//pkg:a\n"), FakeQuery::ok("//pkg:b\n")]);
        let added = |options: &[&str]| {
            let memo = MemoQuery::new(&fake, QueryMemo::new(root, Vec::new()));
            let added = RepositoryOptionsQuery::new(&memo, &strings(options));
            ask(&added, root, "//pkg/...", &[]).unwrap()
        };
        assert_eq!(added(&["--repo_env=A=1"]), ["//pkg:a"]);
        assert_eq!(added(&["--repo_env=A=2"]), ["//pkg:b"]);
        assert_eq!(added(&["--repo_env=A=1"]), ["//pkg:a"]);
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn without_a_memo_or_outside_its_workspace_bazel_is_asked_every_time() {
        let scratch = workspace();
        let root = scratch.path();
        let elsewhere = workspace();
        let fake = FakeQuery::new(vec![FakeQuery::ok("//pkg:a\n"); 4]);
        for _ in 0..2 {
            let memo = MemoQuery::new(&fake, QueryMemo::new(root, Vec::new()));
            drop(ask(&memo, elsewhere.path(), "//pkg/...", &[]).unwrap());
            drop(ask(&fake, root, "//pkg/...", &[]).unwrap());
        }
        assert_eq!(fake.calls().len(), 4);
    }

    #[test]
    fn a_new_answer_drops_the_answers_of_an_older_workspace() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![FakeQuery::ok("//pkg:a\n"), FakeQuery::ok("//pkg:b\n")]);
        let stamps = || {
            std::fs::read_dir(dx_path::state::local_dir(root).join(dx_path::state::QUERY_MEMO))
                .unwrap()
                .count()
        };
        drop(answer(&fake, root, "//pkg/...", &[]));
        assert_eq!(stamps(), 1);
        write_settled(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
        drop(answer(&fake, root, "//pkg/...", &[]));
        assert_eq!(stamps(), 1);
    }

    #[test]
    fn an_invalidation_restamps_the_workspace_within_one_process() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![FakeQuery::ok("//pkg:a\n"), FakeQuery::ok("//pkg:b\n")]);
        let memo = MemoQuery::new(&fake, QueryMemo::new(root, Vec::new()));
        let graph = MemoizedGraphQuery::new(&memo);
        assert_eq!(ask(&graph, root, "//pkg/...", &[]).unwrap(), ["//pkg:a"]);
        write_settled(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
        graph.invalidate();
        assert_eq!(ask(&graph, root, "//pkg/...", &[]).unwrap(), ["//pkg:b"]);
        assert_eq!(fake.calls().len(), 2);
    }
}
