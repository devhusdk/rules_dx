#[cfg(test)]
mod tests {
    use affected_tests::{Affected, select};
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

        fn run(&self, base: &str, query_exit: i32) -> Output {
            let tools = self.sandbox.path().join("tools");
            let _bazel =
                dx_testing::sidecar_named(&tools, "bazel", GRAPH, "loading failed", query_exit);
            let mut command = Command::new(dx_testing::env_file("DX_AFFECTED_TESTS_BIN"));
            let _configured = command
                .arg(base)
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
        let done = repo.run("main", 0);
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
        let done = Repo::new().run("main", 7);
        let stderr = String::from_utf8_lossy(&done.stderr);
        assert!(!done.status.success(), "{stderr}");
        assert!(done.stdout.is_empty(), "{:?}", done.stdout);
        assert!(stderr.contains("loading failed"), "{stderr}");
    }
}
