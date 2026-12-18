use core::fmt;
use std::fs;
use std::io;
use std::path::Path;

use super::{QueryResult, QueryRunner};
use dx_source_stamp::{Answer, QueryMemo};

const QUERY: &str = "query";

const QUERY_FILE: &str = "--query_file=";

impl Answer for QueryResult {
    #[inline]
    fn complete(&self) -> Option<&[u8]> {
        (self.code == Some(0i32)).then_some(self.stdout.as_slice())
    }

    #[inline]
    fn recorded(stdout: Vec<u8>) -> Self {
        Self {
            code: Some(0i32),
            stderr: Vec::new(),
            stdout,
        }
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
    fn query_memo(&self) -> Option<&QueryMemo> {
        Some(&self.memo)
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }

    #[inline]
    fn run_memoized(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let run = || self.inner.run_query(argv, cwd);
        let Some((startup, key)) = memo_key(argv).filter(|_| cwd == self.memo.workspace()) else {
            return run();
        };
        let options: Vec<String> = key
            .iter()
            .skip(startup.saturating_add(2))
            .take_while(|arg| *arg != "--")
            .cloned()
            .collect();
        let startup = key.get(1..startup.saturating_add(1)).unwrap_or_default();
        self.memo.query(&key, &options, startup, run)
    }

    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_query(argv, cwd)
    }
}

fn memo_key(argv: &[String]) -> Option<(usize, Vec<String>)> {
    let startup = argv.iter().skip(1).position(|arg| !arg.starts_with('-'))?;
    if argv.get(startup.saturating_add(1)).map(String::as_str) != Some(QUERY) {
        return None;
    }
    let key = argv
        .iter()
        .map(|arg| match arg.strip_prefix(QUERY_FILE) {
            Some(path) => fs::read_to_string(path)
                .ok()
                .map(|expression| format!("{QUERY_FILE}{expression}")),
            None => Some(arg.clone()),
        })
        .collect::<Option<Vec<String>>>()?;
    Some((startup, key))
}

pub struct Memoized<'runner>(pub &'runner dyn QueryRunner);

impl fmt::Debug for Memoized<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Memoized").finish_non_exhaustive()
    }
}

impl QueryRunner for Memoized<'_> {
    #[inline]
    fn bazel_runs(&self) -> usize {
        self.0.bazel_runs()
    }

    #[inline]
    fn fetch_registry_file(&self, url: &str) -> Option<Vec<u8>> {
        self.0.fetch_registry_file(url)
    }

    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.0.free_disk_bytes(path)
    }

    #[inline]
    fn build_options(&self) -> &[String] {
        self.0.build_options()
    }

    #[inline]
    fn query_memo(&self) -> Option<&QueryMemo> {
        self.0.query_memo()
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.0.run_info(argv, cwd)
    }

    #[inline]
    fn run_memoized(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.0.run_memoized(argv, cwd)
    }

    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.0.run_memoized(argv, cwd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::{FakeQuery, MemoizedGraphQuery};
    use dx_test_scratch::write_settled;
    use dx_testing::cli::strings;

    fn workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-memo-query-");
        write_settled(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write_settled(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
        scratch
    }

    fn query(options: &[&str]) -> Vec<String> {
        let mut argv = strings(&["bazel", "--output_base=/o", "query"]);
        argv.extend(strings(options));
        argv.extend(strings(&["--", "//pkg/..."]));
        argv
    }

    fn partial() -> QueryResult {
        QueryResult {
            code: Some(3i32),
            ..FakeQuery::ok("//pkg:half\n")
        }
    }

    fn answer(fake: &FakeQuery, root: &Path, argv: &[String]) -> Vec<u8> {
        let memo = MemoQuery::new(fake, QueryMemo::new(root, Vec::new()));
        Memoized(&memo).run_query(argv, root).unwrap().stdout
    }

    #[test]
    fn a_new_process_reuses_an_answer_until_a_file_or_an_option_changes() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![
            FakeQuery::ok("//pkg:a\n"),
            FakeQuery::ok("//pkg:b\n"),
            FakeQuery::ok("//pkg:c\n"),
        ]);
        assert_eq!(answer(&fake, root, &query(&[])), b"//pkg:a\n");
        assert_eq!(answer(&fake, root, &query(&[])), b"//pkg:a\n");
        assert_eq!(fake.calls().len(), 1);
        assert_eq!(answer(&fake, root, &query(&["--jobs=2"])), b"//pkg:b\n");
        write_settled(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
        assert_eq!(answer(&fake, root, &query(&[])), b"//pkg:c\n");
        assert_eq!(fake.calls().len(), 3);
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
            drop(answer(&fake, root, &query(&[])));
        }
        assert_eq!(fake.calls().len(), 3);
        assert_eq!(answer(&fake, root, &query(&[])), b"//pkg:a\n");
    }

    #[test]
    fn a_query_file_is_keyed_by_its_expression() {
        let scratch = workspace();
        let root = scratch.path();
        let files = dx_test_scratch::tempdir("dx-memo-query-files-");
        for (name, expression) in [("one", "//pkg/..."), ("two", "//pkg/..."), ("three", "//x")] {
            write_settled(files.path(), name, expression).unwrap();
        }
        let fake = FakeQuery::new(vec![FakeQuery::ok("//pkg:a\n"), FakeQuery::ok("//x:b\n")]);
        let from = |name: &str| {
            let mut argv = strings(&["bazel", "query"]);
            argv.push(format!(
                "--query_file={}",
                files.path().join(name).display()
            ));
            answer(&fake, root, &argv)
        };
        assert_eq!(from("one"), b"//pkg:a\n");
        assert_eq!(from("two"), b"//pkg:a\n");
        assert_eq!(from("three"), b"//x:b\n");
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn other_commands_and_unmarked_queries_ask_bazel_every_time() {
        let scratch = workspace();
        let root = scratch.path();
        let elsewhere = dx_test_scratch::tempdir("dx-memo-query-elsewhere-");
        let fake = FakeQuery::new(vec![FakeQuery::ok("//pkg:a\n"); 6]);
        let cquery = strings(&["bazel", "cquery", "--", "//pkg/..."]);
        for _ in 0..2 {
            drop(answer(&fake, root, &cquery));
            let memo = MemoQuery::new(&fake, QueryMemo::new(root, Vec::new()));
            drop(
                Memoized(&memo)
                    .run_query(&query(&[]), elsewhere.path())
                    .unwrap(),
            );
            drop(memo.run_query(&query(&[]), root).unwrap());
        }
        assert_eq!(fake.calls().len(), 6);
    }

    #[test]
    fn a_new_answer_drops_the_answers_of_an_older_workspace() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![FakeQuery::ok("//pkg:a\n"), FakeQuery::ok("//pkg:b\n")]);
        let stamps = || {
            fs::read_dir(dx_path::state::local_dir(root).join(dx_path::state::QUERY_MEMO))
                .unwrap()
                .count()
        };
        drop(answer(&fake, root, &query(&[])));
        assert_eq!(stamps(), 1);
        write_settled(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
        drop(answer(&fake, root, &query(&[])));
        assert_eq!(stamps(), 1);
    }

    #[test]
    fn an_invalidation_restamps_the_workspace_within_one_process() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![FakeQuery::ok("//pkg:a\n"), FakeQuery::ok("//pkg:b\n")]);
        let memo = MemoQuery::new(&fake, QueryMemo::new(root, Vec::new()));
        let graph = MemoizedGraphQuery::new(&memo);
        let run = || {
            Memoized(&graph)
                .run_query(&query(&[]), root)
                .unwrap()
                .stdout
        };
        assert_eq!(run(), b"//pkg:a\n");
        write_settled(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
        graph.invalidate();
        assert_eq!(run(), b"//pkg:b\n");
        assert_eq!(fake.calls().len(), 2);
    }
}
