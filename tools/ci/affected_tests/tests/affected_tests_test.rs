#[cfg(test)]
mod tests {
    use affected_tests::{Affected, retest, scope, select};
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    const GRAPH: &str = r#"{"type":"SOURCE_FILE","sourceFile":{"name":"//:BUILD.bazel"}}
{"type":"SOURCE_FILE","sourceFile":{"name":"//lib:BUILD.bazel","subinclude":["//rules:defs.bzl","@rules_ruby//ruby:defs.bzl"]}}
{"type":"SOURCE_FILE","sourceFile":{"name":"//rules:BUILD.bazel"}}
{"type":"SOURCE_FILE","sourceFile":{"name":"//lib:src/a.txt"}}
{"type":"GENERATED_FILE","generatedFile":{"name":"//lib:made.txt","generatingRule":"//lib:make"}}
{"type":"RULE","rule":{"name":"//lib:make","ruleInput":["//lib:src/a.txt"]}}
{"type":"RULE","rule":{"name":"//lib:made_test","ruleInput":["//lib:made.txt"],"test":true}}
{"type":"RULE","rule":{"name":"//lib:tree_test","ruleInput":["//lib:tree"],"test":true}}
{"type":"RULE","rule":{"name":"//lib:manual_test","attribute":[{"name":"tags","stringListValue":["manual"]}],"ruleInput":["//lib:made.txt"],"test":true}}
{"type":"RULE","rule":{"name":"//rules:defs_test","ruleInput":["//rules:defs.bzl","//rules:lang.json"],"test":true}}
{"type":"RULE","rule":{"name":"//rules:extensions_test","ruleInput":["//rules:extensions.bzl"],"test":true}}
{"type":"RULE","rule":{"name":"//:user_test","ruleInput":["//lib:make"],"test":true}}
{"type":"PACKAGE_GROUP","packageGroup":{"name":"//lib:friends"}}
"#;

    const LIB_TESTS: [&str; 3] = ["//:user_test", "//lib:made_test", "//lib:tree_test"];

    fn owned(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|&path| path.to_owned()).collect()
    }

    fn affected(present: &[&str], deleted: &[&str]) -> Affected {
        select(GRAPH, &owned(present), &owned(deleted)).expect("select")
    }

    #[test]
    fn a_change_selects_the_tests_that_use_it() {
        for (path, tests) in [
            (
                "lib/src/a.txt",
                ["//:user_test", "//lib:made_test"].as_slice(),
            ),
            ("lib/tree/deep/b.txt", &["//lib:tree_test"]),
            ("lib/BUILD.bazel", &LIB_TESTS),
            (
                "rules/defs.bzl",
                &[
                    "//:user_test",
                    "//lib:made_test",
                    "//lib:tree_test",
                    "//rules:defs_test",
                ],
            ),
            ("patches/rules_ruby/fix.patch", &LIB_TESTS),
        ] {
            let found = affected(&[path], &[]);
            assert_eq!(Vec::from_iter(&found.tests), tests, "{path}");
            assert!(found.unfollowed.is_empty(), "{path}: {found:?}");
        }
    }

    #[test]
    fn a_change_selects_the_tests_that_list_every_path() {
        let listing = r#"{"type":"RULE","rule":{"name":"//:paths_test","ruleInput":["@dx_test_tags_sources//:all_paths.json"],"test":true}}"#;
        let graph = format!("{GRAPH}{listing}\n");
        let found = select(&graph, &owned(&["lib/tree/deep/b.txt"]), &[]).expect("select");
        assert_eq!(
            Vec::from_iter(&found.tests),
            ["//:paths_test", "//lib:tree_test"]
        );
    }

    #[test]
    fn a_deleted_file_selects_the_tests_of_its_package() {
        let found = affected(&[], &["lib/src/gone.txt"]);
        assert_eq!(Vec::from_iter(&found.tests), LIB_TESTS);
    }

    #[test]
    fn names_each_file_whose_users_the_graph_does_not_hold() {
        let paths = [
            "MODULE.bazel",
            "lib/unused.txt",
            "patches/rules_go/fix.patch",
            "rules/extensions.bzl",
            "rules/lang.json",
        ];
        let found = affected(&paths, &[]);
        assert_eq!(found.unfollowed, paths);
        assert_eq!(
            Vec::from_iter(&found.tests),
            ["//rules:defs_test", "//rules:extensions_test"]
        );
    }

    #[test]
    fn rejects_a_query_that_is_cut_off() {
        let error = select(r#"{"type":"RULE","rule":{"na"#, &[], &[]).expect_err("cut off");
        assert!(error.starts_with("bazel query wrote {"), "{error}");
    }

    #[test]
    fn a_moved_main_is_retested_where_both_changes_can_reach() {
        let change = |tests: &[&str], unfollowed: &[&str]| {
            let mut found = Affected::default();
            found.tests = owned(tests).into_iter().collect();
            found.unfollowed = owned(unfollowed);
            found
        };
        for (ours, theirs, tests, extra) in [
            (&[][..], &[][..], &["//:b"][..], false),
            (&["MODULE.bazel"], &[], &["//:b", "//:c"], false),
            (&[], &["MODULE.bazel"], &["//:a", "//:b"], false),
            (&["MODULE.bazel"], &["pins.json"], &["//:a", "//:b"], true),
        ] {
            let mine = change(&["//:a", "//:b"], ours);
            let main = change(&["//:b", "//:c"], theirs);
            let (found, needs_extra) = retest(&mine, &main);
            assert_eq!(Vec::from_iter(found), tests, "{ours:?} {theirs:?}");
            assert_eq!(needs_extra, extra, "{ours:?} {theirs:?}");
        }
    }

    #[test]
    fn a_scope_too_long_to_dispatch_names_folders() {
        assert_eq!(scope(&["//a/b:t", "//:u"]), "//a/b:t //:u");
        let long = format!("//a/b:{}", "t".repeat(70_000));
        assert_eq!(
            scope(&[&long, "//a:u", "//c/...", "//:u"]),
            "//:u //a/... //c/..."
        );
    }

    struct Repo {
        root: PathBuf,
        sandbox: TempDir,
    }

    impl Repo {
        fn new() -> Self {
            let sandbox = tempdir("affected-tests");
            let root = sandbox.path().join("repo");
            write_file(&root, "lib/src/a.txt", "old\n");
            write_file(&root, "rules/defs.bzl", "\n");
            let repo = Self { root, sandbox };
            dx_test_git::init_main(&repo.root, repo.sandbox.path());
            repo.commit();
            repo
        }

        fn commit(&self) {
            for args in [["add", "-A"].as_slice(), &["commit", "-q", "-m", "change"]] {
                let _output = dx_test_git::git_ok(&self.root, self.sandbox.path(), args);
            }
        }

        fn bazel(&self, graph: &str, query_exit: i32) -> PathBuf {
            let tools = self.sandbox.path().join("tools");
            dx_testing::sidecar_named(&tools, "bazel", graph, "loading failed", query_exit)
        }

        fn run(&self, base: &str) -> Output {
            self.binary("DX_AFFECTED_TESTS_BIN", &[base])
        }

        fn git(&self, args: &[&str]) -> String {
            dx_test_git::git_ok(&self.root, self.sandbox.path(), args)
        }

        fn published(&self) -> (PathBuf, PathBuf) {
            let origin = self.sandbox.path().join("origin.git");
            let shown = origin.to_str().expect("utf-8 path");
            let _named = self.git(&["config", "user.name", "test"]);
            let _addressed = self.git(&["config", "user.email", "test@example.invalid"]);
            let _made = self.git(&["init", "-q", "--bare", shown]);
            let _added = self.git(&["remote", "add", "origin", shown]);
            let _main = self.git(&["push", "-q", "origin", "main"]);
            let _switched = self.git(&["switch", "-q", "-c", "work"]);
            write_file(&self.root, "lib/src/a.txt", "new\n");
            self.commit();
            let tools = self.sandbox.path().join("tools");
            let none = r#"{"workflow_runs":[]}"#;
            (origin, dx_testing::sidecar_named(&tools, "gh", none, "", 0))
        }

        fn binary(&self, name: &str, args: &[&str]) -> Output {
            let tools = self.sandbox.path().join("tools");
            let mut command = Command::new(dx_testing::env_file(name));
            let _configured = command
                .args(args)
                .env("TMPDIR", self.sandbox.path())
                .current_dir(Path::new(self.sandbox.path()))
                .env("BUILD_WORKSPACE_DIRECTORY", &self.root)
                .env("PATH", dx_test_git::path_with_git([tools]));
            let _isolated = dx_test_git::isolate_git(&mut command, self.sandbox.path());
            command.run_output().expect("run affected_tests")
        }
    }

    #[test]
    fn prints_the_tests_of_committed_and_uncommitted_changes() {
        let repo = Repo::new();
        let _branch = dx_test_git::git_ok(
            &repo.root,
            repo.sandbox.path(),
            &["switch", "-q", "-c", "work"],
        );
        write_file(&repo.root, "lib/src/a.txt", "new\n");
        repo.commit();
        write_file(&repo.root, "lib/tree/new.txt", "\n");
        let _bazel = repo.bazel(GRAPH, 0);
        let done = repo.run("main");
        let stderr = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{stderr}");
        assert_eq!(
            String::from_utf8_lossy(&done.stdout),
            LIB_TESTS.map(|test| format!("{test}\n")).concat()
        );
        assert!(stderr.contains("3 tests use the 2 files"), "{stderr}");
    }

    #[test]
    fn fails_when_the_query_fails() {
        let repo = Repo::new();
        let _bazel = repo.bazel(GRAPH, 7);
        let done = repo.run("main");
        let stderr = String::from_utf8_lossy(&done.stderr);
        assert!(!done.status.success(), "{stderr}");
        assert!(done.stdout.is_empty(), "{:?}", done.stdout);
        assert!(stderr.contains("loading failed"), "{stderr}");
    }

    #[test]
    fn follows_the_external_repositories_that_build_from_this_one() {
        let repo = Repo::new();
        write_file(&repo.root, "lib/src/a.txt", "new\n");
        let first = format!(
            "{GRAPH}{}\n",
            r#"{"type":"RULE","rule":{"name":"//app:outer_test","ruleInput":["@dx_gazelle//:gazelle","@dx_crates//:serde"],"test":true}}"#
        );
        let bazel = repo.bazel(&first, 0);
        for (call, reply) in [
            r#"{"type":"RULE","rule":{"name":"@dx_gazelle//:gazelle","ruleInput":["@dx_gazelle//:binary"]}}"#,
            r#"{"type":"RULE","rule":{"name":"@dx_gazelle//:binary","ruleInput":["//lib:make"],"test":true}}"#,
        ]
        .iter()
        .enumerate()
        {
            dx_testing::sidecar_reply(
                &bazel,
                &format!("query.{}", call + 1),
                &format!("{reply}\n"),
                "",
                0,
            );
        }
        let done = repo.run("main");
        let stderr = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{stderr}");
        assert_eq!(
            String::from_utf8_lossy(&done.stdout),
            "//:user_test\n//app:outer_test\n//lib:made_test\n"
        );
        let asked = std::fs::read_to_string(bazel.with_extension("args")).expect("arguments");
        assert!(!asked.contains("@dx_crates"), "{asked}");
    }

    #[test]
    fn land_merges_the_commit_it_tested_with_main() {
        let repo = Repo::new();
        let (_origin, gh) = repo.published();
        let bazel = repo.bazel(GRAPH, 0);
        let done = repo.binary("DX_LAND_BIN", &["7"]);
        let stderr = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{stderr}");
        let head = repo.git(&["rev-parse", "HEAD"]);
        assert_eq!(repo.git(&["rev-parse", "origin/work"]), head);
        let merge = std::fs::read_to_string(gh.with_extension("args")).expect("gh arguments");
        assert!(merge.contains("pulls/7/merge\n"), "{merge}");
        assert!(merge.contains(&format!("sha={}", head.trim())), "{merge}");
        let calls = std::fs::read_to_string(bazel.with_extension("calls")).expect("calls");
        assert_eq!(calls, "run\nquery\ntest\n");
    }

    #[test]
    fn land_merges_nothing_when_a_step_fails() {
        for step in ["run", "test"] {
            let repo = Repo::new();
            let (_origin, gh) = repo.published();
            let bazel = repo.bazel(GRAPH, 0);
            dx_testing::sidecar_reply(&bazel, step, "", "failed", 3);
            let done = repo.binary("DX_LAND_BIN", &["7"]);
            assert!(!done.status.success(), "{step}");
            let sent = std::fs::read_to_string(gh.with_extension("args")).expect("gh arguments");
            assert!(!sent.contains("pulls/7/merge"), "{step}: {sent}");
        }
    }

    fn move_main_on_push(repo: &Repo, origin: &Path, file: &str) {
        let _branch = repo.git(&["switch", "-q", "-c", "other", "main"]);
        write_file(&repo.root, file, "moved\n");
        repo.commit();
        let _next = repo.git(&["push", "-q", "origin", "other:next"]);
        let _back = repo.git(&["switch", "-q", "work"]);
        let hooks = origin.join("hooks");
        std::fs::create_dir_all(&hooks).expect("hooks");
        let _hook = dx_testing::stub_tool(&hooks, "post-receive");
    }

    #[cfg(unix)]
    #[test]
    fn land_tests_again_only_what_a_moved_main_can_change() {
        for (file, calls) in [
            ("rules/defs.bzl", "run\nquery\ntest\nrun\nquery\ntest\n"),
            ("lib/tree/b.txt", "run\nquery\ntest\nrun\nquery\n"),
        ] {
            let repo = Repo::new();
            let (origin, gh) = repo.published();
            move_main_on_push(&repo, &origin, file);
            let bazel = repo.bazel(GRAPH, 0);
            let done = repo.binary("DX_LAND_BIN", &["7"]);
            let stderr = String::from_utf8_lossy(&done.stderr);
            assert!(done.status.success(), "{file}: {stderr}");
            let seen = std::fs::read_to_string(bazel.with_extension("calls")).expect("calls");
            assert_eq!(seen, calls, "{file}");
            assert!(repo.root.join(file).exists(), "{file}");
            let head = repo.git(&["rev-parse", "HEAD"]);
            let merge = std::fs::read_to_string(gh.with_extension("args")).expect("gh arguments");
            assert!(merge.contains(&format!("sha={}", head.trim())), "{merge}");
        }
    }

    fn run(head: &str, conclusion: &str) -> String {
        format!(
            r#"{{"id":5,"html_url":"https://example.invalid/5","display_title":"evidence land-7","head_sha":"{head}","status":"completed","conclusion":"{conclusion}"}}"#
        )
    }

    fn running(head: &str) -> String {
        run(head, "").replace("completed", "in_progress")
    }

    const DISPATCHED: &str = r#"{"workflow_run_id":5,"html_url":"https://example.invalid/5"}"#;

    fn many_tests() -> String {
        (0..501)
            .map(|index| {
                format!(
                    r#"{{"type":"RULE","rule":{{"name":"//lib:case{index}_test","test":true}}}}"#
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn calls_of(tool: &Path) -> String {
        std::fs::read_to_string(tool.with_extension("calls")).expect("calls")
    }

    fn sent_by(gh: &Path) -> String {
        std::fs::read_to_string(gh.with_extension("args")).expect("gh arguments")
    }

    #[test]
    fn land_takes_over_the_run_an_interrupted_land_started() {
        for (conclusion, calls) in [
            ("success", "run\nquery\n"),
            ("failure", "run\nquery\ntest\n"),
        ] {
            let repo = Repo::new();
            let (_origin, gh) = repo.published();
            let bazel = repo.bazel(GRAPH, 0);
            let head = repo.git(&["rev-parse", "HEAD"]);
            let earlier = run(head.trim(), conclusion);
            dx_testing::sidecar_reply(
                &gh,
                "api.0",
                &format!(r#"{{"workflow_runs":[{earlier}]}}"#),
                "",
                0,
            );
            dx_testing::sidecar_reply(&gh, "api.1", &earlier, "", 0);
            let done = repo.binary("DX_LAND_BIN", &["7"]);
            let stderr = String::from_utf8_lossy(&done.stderr);
            assert!(done.status.success(), "{conclusion}: {stderr}");
            let seen = std::fs::read_to_string(bazel.with_extension("calls")).expect("calls");
            assert_eq!(seen, calls, "{conclusion}");
        }
    }

    #[test]
    fn land_runs_a_large_set_on_github_and_merges_only_what_passed_there() {
        for (tested_head, conclusion, merged) in [
            (true, "success", true),
            (true, "failure", false),
            (false, "success", false),
        ] {
            let repo = Repo::new();
            let (_origin, gh) = repo.published();
            let bazel = repo.bazel(GRAPH, 0);
            dx_testing::sidecar_reply(&bazel, "query.1", &many_tests(), "", 0);
            let head = repo.git(&["rev-parse", "HEAD"]);
            let ran = if tested_head { head.trim() } else { "0" };
            dx_testing::sidecar_reply(&gh, "api.1", DISPATCHED, "", 0);
            dx_testing::sidecar_reply(&gh, "api.2", &run(ran, conclusion), "", 0);
            let done = repo.binary("DX_LAND_BIN", &["7", "//lib/..."]);
            let stderr = String::from_utf8_lossy(&done.stderr);
            assert_eq!(done.status.success(), merged, "{conclusion}: {stderr}");
            let sent = sent_by(&gh);
            assert!(
                sent.contains("inputs[scope]=//:user_test //lib:made_test //lib/...\n"),
                "{sent}"
            );
            assert_eq!(sent.contains("pulls/7/merge\n"), merged, "{sent}");
            assert_eq!(
                calls_of(&bazel),
                "run\nquery\nquery\ntest\n",
                "{conclusion}"
            );
        }
    }

    #[test]
    fn land_dispatches_nothing_when_the_nearest_tests_fail_here() {
        let repo = Repo::new();
        let (_origin, gh) = repo.published();
        let bazel = repo.bazel(GRAPH, 0);
        dx_testing::sidecar_reply(&bazel, "query.1", &many_tests(), "", 0);
        dx_testing::sidecar_reply(&bazel, "test", "", "failed", 3);
        let done = repo.binary("DX_LAND_BIN", &["7", "//lib/..."]);
        assert!(!done.status.success());
        let sent = sent_by(&gh);
        assert!(!sent.contains("dispatches"), "{sent}");
    }

    #[test]
    fn land_runs_named_patterns_here_when_their_tests_fit() {
        let repo = Repo::new();
        let (_origin, gh) = repo.published();
        let bazel = repo.bazel(GRAPH, 0);
        let done = repo.binary("DX_LAND_BIN", &["7", "//lib/..."]);
        let stderr = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{stderr}");
        assert_eq!(calls_of(&bazel), "run\nquery\nquery\ntest\n");
        let sent = sent_by(&gh);
        assert!(!sent.contains("dispatches"), "{sent}");
    }

    #[test]
    fn land_cancels_its_run_of_a_superseded_commit() {
        let repo = Repo::new();
        let (_origin, gh) = repo.published();
        let _bazel = repo.bazel(GRAPH, 0);
        let older = repo.git(&["rev-parse", "HEAD~1"]);
        let listed = format!(r#"{{"workflow_runs":[{}]}}"#, running(older.trim()));
        dx_testing::sidecar_reply(&gh, "api.0", &listed, "", 0);
        dx_testing::sidecar_reply(&gh, "api.1", "{}", "", 0);
        let done = repo.binary("DX_LAND_BIN", &["7"]);
        let stderr = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{stderr}");
        let sent = sent_by(&gh);
        assert!(sent.contains("actions/runs/5/cancel\n"), "{sent}");
    }

    #[cfg(unix)]
    #[test]
    fn land_cancels_its_run_when_another_commit_is_pushed() {
        let repo = Repo::new();
        let (_origin, gh) = repo.published();
        let bazel = repo.bazel(GRAPH, 0);
        dx_testing::sidecar_reply(&bazel, "query.1", &many_tests(), "", 0);
        let older = repo.git(&["rev-parse", "HEAD~1"]);
        let head = repo.git(&["rev-parse", "HEAD"]);
        let _tracked = repo.git(&["push", "-q", "origin", "work"]);
        let _moved = repo.git(&["remote", "set-url", "--push", "origin", "moved.git"]);
        let _made = repo.git(&["init", "-q", "--bare", "moved.git"]);
        let _left = repo.git(&[
            "push",
            "-q",
            "-f",
            "../origin.git",
            &format!("{}:refs/heads/work", older.trim()),
        ]);
        std::fs::write(repo.root.join(".git/info/exclude"), "moved.git\n").expect("exclude");
        dx_testing::sidecar_reply(&gh, "api.1", DISPATCHED, "", 0);
        dx_testing::sidecar_reply(&gh, "api.2", &running(head.trim()), "", 0);
        dx_testing::sidecar_reply(&gh, "api.3", "{}", "", 0);
        let done = repo.binary("DX_LAND_BIN", &["7", "//lib/..."]);
        let stderr = String::from_utf8_lossy(&done.stderr);
        assert!(!done.status.success(), "{stderr}");
        let sent = sent_by(&gh);
        assert!(sent.contains("actions/runs/5/cancel\n"), "{sent}");
        assert!(!sent.contains("pulls/7/merge"), "{sent}");
    }
}
