#[cfg(test)]
mod tests {
    use super::super::test_support::Harness;
    use super::*;
    use core::cell::RefCell;
    use dx_plan::args;
    use dx_plan::args::grammar;
    use dx_plan::plan::managed_aspects;
    use dx_plan::resolve::{PersistentGraphQuery, QueryResult};
    use dx_test_scratch::write;
    use dx_testing::cli;
    use std::fs;
    use std::io::Error;
    use std::io::ErrorKind;
    use std::path::PathBuf;
    use std::process::Command as Process;

    const COMMITS_ON: &str = "schema_version = 1\n[check]\ncommits = \"conventional\"\n";

    const OVERRIDE: &str = "module(name = \"x\")\nbazel_dep(name = \"lib\", version = \"0\")\nlocal_path_override(module_name = \"lib\", path = \"../lib\")\n";

    struct GitRunner {
        bazel: RefCell<Vec<String>>,
        expressions: RefCell<Vec<String>>,
    }

    impl GitRunner {
        fn new(answers: &[&str]) -> Self {
            Self {
                bazel: RefCell::new(answers.iter().map(ToString::to_string).collect()),
                expressions: RefCell::new(Vec::new()),
            }
        }
    }

    impl QueryRunner for GitRunner {
        fn bazel_runs(&self) -> usize {
            self.expressions.borrow().len()
        }

        fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            if argv[0] == "git" {
                let out = Process::new("git")
                    .args(&argv[1..])
                    .current_dir(cwd)
                    .output()?;
                return Ok(QueryResult {
                    code: out.status.code(),
                    stderr: out.stderr,
                    stdout: out.stdout,
                });
            }
            let seen = if let Some(path) = argv
                .iter()
                .find_map(|arg| arg.strip_prefix("--query_file="))
            {
                fs::read_to_string(path)?
            } else {
                argv.last().cloned().unwrap_or_default()
            };
            self.expressions.borrow_mut().push(seen);
            let answer = self.bazel.borrow_mut().remove(0);
            Ok(QueryResult {
                code: Some(0),
                stderr: Vec::new(),
                stdout: answer.into_bytes(),
            })
        }
    }

    struct Case<'input> {
        changed: &'input str,
        format: &'input [&'input str],
        lint: &'input [&'input str],
        scope: LintScope,
        tests: &'input [&'input str],
        typecheck: &'input [&'input str],
    }

    fn widened_plan(entries: &[(&str, &str)]) -> AffectedPlan {
        AffectedPlan {
            base: "1a2b3c4d5e6f7890".to_owned(),
            changed_files: vec!["core/quality/fixtures.bzl".to_owned()],
            coverage_tests: None,
            fallback: None,
            format: Vec::new(),
            generate: Vec::new(),
            graph: None,
            lint: Vec::new(),
            targets: Vec::new(),
            tests: Vec::new(),
            typecheck: Vec::new(),
            queried_bazel: false,
            unscoped: false,
            skipped_packages: Vec::new(),
            whole_repo: false,
            widened: entries
                .iter()
                .map(|&(scope, reason)| WidenedScope {
                    scope: scope.to_owned(),
                    reason: reason.to_owned(),
                    repos: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn root_package_labels_are_audited_only_when_a_root_scoped_set_exists() {
        let lock = Ecosystem::Npm.lockfiles()[0].as_str();
        let set = |package: &str| {
            format!(
                "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//{package}:{lock}\")\n"
            )
        };
        let root = dx_test_scratch::scratch("dx-affected-root-scope-").unwrap();
        write(root.path(), "MODULE.bazel", &set("")).unwrap();
        assert!(audit_owned(root.path(), "//:node_modules"));
        assert!(!audit_owned(root.path(), "//foo:bar"));
        let other = dx_test_scratch::scratch("dx-affected-other-scope-").unwrap();
        write(other.path(), "MODULE.bazel", &set("apps/web")).unwrap();
        assert!(!audit_owned(other.path(), "//:node_modules"));
    }

    #[test]
    fn widened_summary_caps_names_and_json_keeps_all() {
        let scopes: Vec<String> = (0i32..480i32).map(|n| format!("//p{n}:all")).collect();
        let entries: Vec<(&str, &str)> = scopes
            .iter()
            .map(|scope| (scope.as_str(), "loads core/quality/fixtures.bzl"))
            .collect();
        let plan = widened_plan(&entries);
        let summary = plan.summary();
        assert!(
            summary.contains("//p0:all (loads core/quality/fixtures.bzl)"),
            "{summary}"
        );
        assert!(
            summary.contains("//p2:all (loads core/quality/fixtures.bzl)"),
            "{summary}"
        );
        assert!(summary.contains("and 477 more"), "{summary}");
        assert!(!summary.contains("//p3:all"), "{summary}");
        let json = plan.json(Command::Build);
        assert_eq!(json["widened"].as_array().map(Vec::len), Some(480));
    }

    #[test]
    fn skipped_packages_are_listed_in_json_and_warned_once() {
        let mut plan = widened_plan(&[]);
        assert_eq!(plan.skipped_warning(), None);
        assert!(plan.json(Command::Test).get("skipped_packages").is_none());
        plan.skipped_packages = vec!["//broken".to_owned(), "//other".to_owned()];
        assert_eq!(
            plan.json(Command::Test)["skipped_packages"],
            json!(["//broken", "//other"])
        );
        assert_eq!(
            plan.skipped_warning().as_deref(),
            Some("dx: warning: skipped 2 packages that fail to load: //broken, //other")
        );
    }

    #[test]
    fn widened_summary_lists_everything_scope_first() {
        let plan = widened_plan(&[
            ("//a:all", "r"),
            ("//a:all", "r"),
            ("//b:all", "r"),
            ("//...", "workspace input MODULE.bazel"),
        ]);
        let summary = plan.summary();
        assert!(
            summary.ends_with(
                "; widened to //... (workspace input MODULE.bazel), //a:all (r), //b:all (r)"
            ),
            "{summary}"
        );
    }

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        drop(
            dx_test_scratch::git(root, root, &["init", "--quiet", "--initial-branch=main"])
                .unwrap(),
        );
        write(root, "MODULE.bazel", "module(name = \"x\")\n").unwrap();
        write(root, "a/BUILD.bazel", "").unwrap();
        write(root, "a/a.txt", "a\n").unwrap();
        write(root, "a/b.txt", "b\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "base"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "-b", "topic"]).unwrap());
        dir
    }

    fn graph() -> String {
        let rules = [
            json!({"name": "//a:lib", "ruleInput": ["//a:a.txt", "//a:b.txt", "//a:new.txt", "//a:key.txt", "//a:c.txt"]}),
            json!({"name": "//a:t", "ruleClass": "sh_test", "ruleInput": ["//a:lib"]}),
            json!({"name": "//a:m", "ruleInput": ["//a:lib"], "attribute": [{"name": "tags", "stringListValue": ["manual"]}]}),
            json!({"name": "//a:android", "ruleInput": ["@@rules_android++sdk+androidsdk//:core"]}),
            json!({"name": "//a:ruby", "ruleInput": ["@@rules_ruby++ruby+ruby_x86_64_windows//:ruby"]}),
        ];
        rules
            .iter()
            .map(|rule| json!({"type": "RULE", "rule": rule}).to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn run(root: &Path, command: Command, answers: &[&str]) -> (AffectedPlan, GitRunner) {
        run_linting(root, command, LintScope::DirectUsers, answers)
    }

    fn run_linting(
        root: &Path,
        command: Command,
        lint: LintScope,
        answers: &[&str],
    ) -> (AffectedPlan, GitRunner) {
        run_with_aspects(root, command, lint, &[], answers)
    }

    fn run_with_aspects(
        root: &Path,
        command: Command,
        lint: LintScope,
        aspects: &[String],
        answers: &[&str],
    ) -> (AffectedPlan, GitRunner) {
        let runner = GitRunner::new(answers);
        let base = affected_base(root, &runner, None).expect("base");
        let plan = plan(command, root, &runner, &[], aspects, base, lint).expect("plan");
        assert!(runner.bazel.borrow().is_empty(), "unused bazel answers");
        (plan, runner)
    }

    #[test]
    fn generate_scope_visits_only_the_root_for_the_bazel_lock() {
        let dir = dx_test_scratch::scratch("dx-affected-generate-lock-").unwrap();
        write(dir.path(), "svc/a.py", "x = 1\n").unwrap();
        let files = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        assert_eq!(
            generate_scope(dir.path(), &files(&["MODULE.bazel.lock", "svc/a.py"])),
            ["//:all", "//svc:all"]
        );
        assert_eq!(
            generate_scope(dir.path(), &files(&["MODULE.bazel.lock"])),
            ["//:all"]
        );
        assert_eq!(
            generate_scope(dir.path(), &files(&["MODULE.bazel", "svc/a.py"])),
            ["//:all", "//svc:all"]
        );
    }

    #[test]
    fn generate_scope_visits_the_root_for_what_can_stale_the_lock() {
        let dir = dx_test_scratch::scratch("dx-affected-generate-root-lock-").unwrap();
        write(dir.path(), "svc/a.py", "x = 1\n").unwrap();
        for file in [
            "patches/rules_rust/fix.patch",
            "third_party/fix.patch",
            "tools/ext.bzl",
            "rust/extensions.MODULE.bazel",
            "MODULE.bazel.lock",
        ] {
            let scope = generate_scope(dir.path(), &[file.to_owned()]);
            assert!(
                scope.iter().any(|pattern| pattern == "//:all"),
                "{file}: {scope:?}"
            );
        }
        assert_eq!(
            generate_scope(dir.path(), &["svc/a.py".to_owned()]),
            ["//svc:all"]
        );
    }

    #[test]
    fn generate_scope_leaves_out_what_gazelle_never_visits() {
        let dir = dx_test_scratch::scratch("dx-affected-generate-excluded-").unwrap();
        let root = dir.path();
        write(root, ".bazelignore", "# disposable\n./dist/\n").unwrap();
        write(
            root,
            "BUILD.bazel",
            "# gazelle:exclude fixtures/raw\n# gazelle:exclude **/gen\n",
        )
        .unwrap();
        write(root, "lib/BUILD", "# gazelle:exclude vendored\n").unwrap();
        for file in [
            "dist/out.txt",
            "fixtures/raw/a.py",
            "fixtures/rawer/a.py",
            "lib/vendored/x/a.py",
            "lib/gen/a.py",
            "distro/a.py",
        ] {
            write(root, file, "x = 1\n").unwrap();
        }
        let scope = |names: &[&str]| -> Vec<String> {
            let names_2: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
            generate_scope(root, &names_2)
        };
        assert!(
            scope(&["dist/out.txt", "fixtures/raw/a.py", "lib/vendored/x/a.py"]).is_empty(),
            "generated and vendored paths are out of scope"
        );
        assert_eq!(
            scope(&["fixtures/rawer/a.py", "lib/gen/a.py", "distro/a.py"]),
            ["//distro:all", "//fixtures/rawer:all", "//lib/gen:all"]
        );
    }

    #[test]
    fn generate_scope_keeps_a_lock_set_under_an_excluded_path() {
        let dir = dx_test_scratch::scratch("dx-affected-generate-lock-set-").unwrap();
        let root = dir.path();
        let hub = dx_families::hub("composer").expect("composer hub");
        write(
            root,
            "MODULE.bazel",
            &format!(
                "{e} = use_extension(\"{x}\", \"{e}\")\n{e}.{tag}(name = \"web\", lock = \"//fixtures/php:{lock}\")\n",
                e = hub.ecosystem,
                x = hub.extension,
                tag = hub.tag.as_deref().expect("tag"),
                lock = hub.lock.as_deref().expect("lock"),
            ),
        )
        .unwrap();
        write(root, "BUILD.bazel", "# gazelle:exclude fixtures\n").unwrap();
        let manifest = format!("fixtures/php/{}", hub.manifest);
        write(root, &manifest, "{}").unwrap();
        write(root, "fixtures/raw/a.py", "x = 1\n").unwrap();
        assert_eq!(
            generate_scope(root, &[manifest, "fixtures/raw/a.py".to_owned()]),
            ["//fixtures/php:all"]
        );
    }

    #[test]
    fn generate_scope_keeps_crate_inputs_under_an_excluded_path() {
        let dir = dx_test_scratch::scratch("dx-affected-generate-crate-").unwrap();
        let root = dir.path();
        let hub = dx_families::hub("cargo").expect("cargo hub");
        write(
            root,
            "MODULE.bazel",
            &format!(
                "{e} = use_extension(\"{x}\", \"{e}\")\n{e}.{tag}(name = \"fx\", cargo_lock = \"//fixtures/native:{lock}\", cargo_toml = \"//fixtures/native:{manifest}\")\n",
                e = hub.ecosystem,
                x = hub.extension,
                tag = hub.tag.as_deref().expect("tag"),
                lock = hub.lock.as_deref().expect("lock"),
                manifest = hub.manifest,
            ),
        )
        .unwrap();
        write(root, "BUILD.bazel", "# gazelle:exclude fixtures\n").unwrap();
        let manifest = format!("fixtures/native/{}", hub.manifest);
        let lock = format!("fixtures/native/{}", hub.lock.as_deref().expect("lock"));
        write(root, &manifest, "").unwrap();
        write(root, &lock, "").unwrap();
        write(root, "fixtures/native/src/a.rs", "").unwrap();
        for (changed, expected) in [
            (vec![manifest], vec!["//fixtures/native:all"]),
            (vec![lock], vec!["//fixtures/native:all"]),
            (vec!["fixtures/native/src/a.rs".to_owned()], vec![]),
        ] {
            assert_eq!(generate_scope(root, &changed), expected, "{changed:?}");
        }
    }

    #[test]
    fn a_check_with_only_excluded_changes_skips_generate() {
        let dir = repo();
        let root = dir.path();
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "main"]).unwrap());
        write(root, "BUILD.bazel", "# gazelle:exclude a\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "exclude"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "-B", "topic"]).unwrap());
        write(root, "a/a.txt", "changed\n").unwrap();
        let (plan, _) = run(root, Command::Check, &[&graph()]);
        assert!(!plan.targets.is_empty(), "expected non-empty");
        assert!(plan.generate.is_empty(), "{:?}", plan.generate);
    }

    #[test]
    fn generate_scope_uses_the_nearest_existing_directory() {
        let dir = dx_test_scratch::scratch("dx-affected-generate-scope-").unwrap();
        write(dir.path(), "svc/new.py", "x = 1\n").unwrap();
        write(dir.path(), "lib/a/b.py", "x = 1\n").unwrap();
        let files = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        assert_eq!(
            generate_scope(
                dir.path(),
                &files(&["svc/new.py", "svc/gone/x.py", "lib/a/b.py"])
            ),
            files(&["//lib/a:all", "//svc:all"])
        );
        assert_eq!(
            generate_scope(dir.path(), &files(&["README.md", "svc/new.py"])),
            files(&["//:all", "//svc:all"])
        );
    }

    #[test]
    fn writable_paths_are_the_changed_files_and_their_package_build_files() {
        let dir = dx_test_scratch::scratch("dx-affected-writable-").unwrap();
        write(dir.path(), "BUILD.bazel", "").unwrap();
        write(dir.path(), "svc/BUILD", "").unwrap();
        write(dir.path(), "svc/src/a.rs", "").unwrap();
        write(dir.path(), "svc/sub/BUILD.bazel", "").unwrap();
        write(dir.path(), "lib/b.py", "").unwrap();
        let files = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        assert_eq!(
            writable_paths(
                dir.path(),
                &files(&["svc/src/a.rs", "lib/b.py", "svc/gone/c.rs", "README.md"])
            ),
            files(&[
                "BUILD.bazel",
                "README.md",
                "lib/b.py",
                "svc/BUILD",
                "svc/gone/c.rs",
                "svc/src/a.rs",
            ])
        );
    }

    #[test]
    fn empty_selection_reports_mode_for_every_affected_command() {
        use clap::ValueEnum as _;
        let dir = repo();
        let (plan, _) = run(dir.path(), Command::Test, &[]);
        let cases: [(&[&str], &str); 17] = [
            (&["check", "--affected", "--output=json"], "check"),
            (
                &["check", "--apply", "--affected", "--output=json"],
                "default",
            ),
            (&["lint", "--affected", "--output=json"], "check"),
            (
                &["lint", "--apply", "--affected", "--output=json"],
                "default",
            ),
            (&["typecheck", "--affected", "--output=json"], "check"),
            (
                &["typecheck", "--apply", "--affected", "--output=json"],
                "default",
            ),
            (&["format", "--affected", "--output=json"], "check"),
            (
                &["format", "--apply", "--affected", "--output=json"],
                "default",
            ),
            (&["generate", "--affected", "--output=json"], "check"),
            (
                &["generate", "--apply", "--affected", "--output=json"],
                "default",
            ),
            (&["build", "--affected", "--output=json"], "default"),
            (&["test", "--affected", "--output=json"], "default"),
            (&["coverage", "--affected", "--output=json"], "default"),
            (&["fetch", "--affected", "--output=json"], "default"),
            (&["security", "--affected", "--output=json"], "default"),
            (&["license", "--affected", "--output=json"], "default"),
            (&["check", "--affected", "--output=json"], "check"),
        ];
        let mut covered: Vec<String> = cases
            .iter()
            .map(|&(words, _)| words[0].to_owned())
            .collect();
        covered.sort();
        covered.dedup();
        let mut every: Vec<String> = Command::value_variants()
            .iter()
            .filter(|command| {
                !matches!(**command, Command::Watch | Command::Deploy)
                    && grammar::accepts_long(**command, "affected")
            })
            .map(|command| command.name().to_owned())
            .collect();
        every.sort();
        assert_eq!(
            covered, every,
            "cases must cover every command that takes --affected"
        );
        for (words, expected) in cases {
            let invocation = args::parse(&cli::strings(words)).expect("parses");
            let mut out = Vec::new();
            assert_eq!(
                finished_empty(
                    &invocation,
                    &plan,
                    Path::new("/nonexistent"),
                    &mut out,
                    &mut Vec::new()
                ),
                0i32,
                "{words:?}"
            );
            let text = String::from_utf8(out).expect("utf8");
            let first: Value =
                serde_json::from_str(text.lines().next().expect("line")).expect("json");
            assert_eq!(first["mode"], expected, "{words:?}");
            assert!(first["affected"].is_object(), "{words:?}");
            if words[0] == "check" {
                assert_eq!(first["affected"]["tests"], json!([]), "{words:?}");
            } else if words[0] == "test" {
                assert!(first["affected"].get("tests").is_none(), "{words:?}");
            }
        }
    }

    fn commits_repo(subject: &str) -> tempfile::TempDir {
        let dir = repo();
        let root = dir.path();
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "main"]).unwrap());
        write(root, "dx.toml", COMMITS_ON).unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(
            dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "chore: config"])
                .unwrap(),
        );
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "-B", "topic"]).unwrap());
        drop(
            dx_test_scratch::git(
                root,
                root,
                &["commit", "--quiet", "--allow-empty", "-m", subject],
            )
            .unwrap(),
        );
        dir
    }

    fn empty_exit(root: &Path, words: &[&str]) -> (i32, String, String) {
        let (plan, _) = run(root, Command::Check, &[]);
        assert!(plan.empty());
        let invocation = args::parse(&cli::strings(words)).expect("parses");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = finished_empty(&invocation, &plan, root, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).expect("utf8"),
            String::from_utf8(err).expect("utf8"),
        )
    }

    #[test]
    fn empty_selection_in_diff_mode_leaves_stdout_empty() {
        let dir = repo();
        for words in [
            ["format", "--affected", "--diff"],
            ["lint", "--affected", "--diff"],
            ["check", "--affected", "--diff"],
        ] {
            let (code, out, err) = empty_exit(dir.path(), &words);
            assert_eq!(code, 0i32, "{words:?}");
            assert_eq!(out, "", "{words:?}");
            assert_eq!(err, "no affected targets\n", "{words:?}");
        }
        let (code, out, err) = empty_exit(dir.path(), &["format", "--affected"]);
        assert_eq!(code, 0i32);
        assert_eq!(out, "no affected targets\n");
        assert_eq!(err, "");
    }

    #[test]
    fn finished_empty_check_lints_commit_subjects() {
        let dir = commits_repo("update stuff");
        let (code, out, err) = empty_exit(dir.path(), &["check", "--affected"]);
        assert_eq!(code, 1i32);
        assert!(out.contains("no affected targets"), "{out}");
        assert!(
            err.contains("update stuff: not a conventional commit"),
            "{err}"
        );
    }

    #[test]
    fn finished_empty_check_lints_commit_subjects_in_json() {
        let dir = commits_repo("update stuff");
        let (code, out, _) = empty_exit(dir.path(), &["check", "--affected", "--output=json"]);
        assert_eq!(code, 1i32);
        let notice = out.find("commit_not_conventional").expect("notice");
        let finished = out.find("command_finished").expect("finished");
        assert!(notice < finished, "{out}");
        assert!(out.contains("\"exit_code\":1"), "{out}");
    }

    #[test]
    fn finished_empty_skips_the_lint_for_apply_and_other_commands() {
        let dir = commits_repo("update stuff");
        for words in [
            &["check", "--apply", "--affected"][..],
            &["lint", "--affected"][..],
        ] {
            let (code, _, err) = empty_exit(dir.path(), words);
            assert_eq!(code, 0i32, "{words:?}");
            assert!(err.is_empty(), "{words:?}: {err}");
        }
    }

    #[test]
    fn finished_empty_check_passes_conventional_subjects() {
        let dir = commits_repo("fix: update stuff");
        let (code, _, err) = empty_exit(dir.path(), &["check", "--affected"]);
        assert_eq!(code, 0i32);
        assert!(err.is_empty(), "{err}");
    }

    #[test]
    fn clean_tree_selects_nothing() {
        let dir = repo();
        let (plan, runner) = run(dir.path(), Command::Test, &[]);
        assert!(plan.empty());
        assert!(plan.changed_files.is_empty(), "{:?}", plan.changed_files);
        assert!(runner.expressions.borrow().is_empty());
    }

    #[test]
    fn merge_base_diff_working_tree_and_untracked_files_count() {
        let dir = repo();
        let root = dir.path();
        write(root, "a/a.txt", "committed\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-am", "topic"]).unwrap());
        write(root, "a/b.txt", "unstaged\n").unwrap();
        write(root, "a/new.txt", "new\n").unwrap();
        let graph = graph();
        let (plan, runner) = run(root, Command::Build, &[&graph]);
        assert_eq!(plan.changed_files, ["a/a.txt", "a/b.txt", "a/new.txt"]);
        assert_eq!(plan.targets, ["//a:lib", "//a:t"]);
        assert!(plan.widened.is_empty(), "{:?}", plan.widened);
        assert_eq!(runner.expressions.borrow().len(), 1);
    }

    #[test]
    fn since_replaces_the_merge_base() {
        let dir = repo();
        let root = dir.path();
        write(root, "a/a.txt", "first\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-am", "first"]).unwrap());
        write(root, "a/b.txt", "second\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-am", "second"]).unwrap());
        let runner = GitRunner::new(&[]);
        let base = since_base(root, &runner, "HEAD~1").expect("base");
        let graph = graph();
        let runner_3 = GitRunner::new(&[&graph]);
        let plan = plan(
            Command::Build,
            root,
            &runner_3,
            &[],
            &[],
            base.clone(),
            LintScope::DirectUsers,
        )
        .expect("plan");
        assert_eq!(plan.changed_files, ["a/b.txt"]);
        assert_eq!(plan.base, base);
        let (all, _) = run(root, Command::Build, &[&graph]);
        assert_eq!(all.changed_files, ["a/a.txt", "a/b.txt"]);
    }

    #[test]
    fn the_universe_query_never_names_rdeps_or_external_repos() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = graph();
        let (_, runner) = run(dir.path(), Command::Build, &[&graph]);
        for expression in runner.expressions.borrow().iter() {
            assert_eq!(expression, "kind('rule', //...)");
        }
    }

    #[test]
    fn rules_that_reach_unloadable_or_other_platform_repos_do_not_matter() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = graph();
        let (plan, _) = run(dir.path(), Command::Build, &[&graph]);
        assert_eq!(plan.targets, ["//a:lib", "//a:t"]);
        assert!(
            !plan
                .targets
                .iter()
                .any(|target| target == "//a:android" || target == "//a:ruby")
        );
    }

    #[test]
    fn renames_count_both_paths_and_keep_owners() {
        let dir = repo();
        let root = dir.path();
        drop(dx_test_scratch::git(root, root, &["mv", "a/a.txt", "a/c.txt"]).unwrap());
        let graph = graph();
        let (plan, _) = run(root, Command::Lint, &[&graph]);
        assert_eq!(plan.changed_files, ["a/a.txt", "a/c.txt"]);
        assert!(plan.widened.is_empty(), "{:?}", plan.widened);
        assert_eq!(plan.targets, ["//a:lib", "//a:t"]);
    }

    #[test]
    fn workspace_inputs_widen_to_everything_with_a_reason() {
        let dir = repo();
        write(dir.path(), "MODULE.bazel", "module(name = \"y\")\n").unwrap();
        let (plan, runner) = run(dir.path(), Command::Test, &[]);
        assert_eq!(plan.targets, ["//..."]);
        assert_eq!(plan.widened[0].scope, "//...");
        assert_eq!(plan.widened[0].reason, "MODULE.bazel changes module");
        assert!(plan.summary().contains("widened to //..."));
        assert!(runner.expressions.borrow().is_empty());
    }

    fn deploy_graph(ship_tags: &[&str]) -> String {
        [
            json!({"name": "//a:ship", "ruleClass": "deployment", "ruleInput": ["//a:lib"], "attribute": [{"name": "tags", "stringListValue": ship_tags}]}),
            json!({"name": "//a:stage", "ruleClass": "deployment", "ruleInput": ["//a:lib"], "attribute": [{"name": "tags", "stringListValue": ["manual"]}]}),
        ]
        .iter()
        .map(|rule| json!({"type": "RULE", "rule": rule}).to_string())
        .collect::<Vec<_>>()
        .join("\n")
    }

    #[test]
    fn widened_deploy_selects_every_release_deployment() {
        let dir = repo();
        write(dir.path(), "MODULE.bazel", "module(name = \"y\")\n").unwrap();
        let graph = deploy_graph(&["release"]);
        let (plan, runner) = run(dir.path(), Command::Deploy, &[&graph]);
        assert_eq!(plan.targets, ["//a:ship"]);
        assert_eq!(plan.widened[0].scope, "//...");
        assert_eq!(*runner.expressions.borrow(), ["kind('rule', //...)"]);
    }

    #[test]
    fn widened_deploy_without_release_deployments_selects_nothing() {
        let dir = repo();
        write(dir.path(), "MODULE.bazel", "module(name = \"y\")\n").unwrap();
        let graph = deploy_graph(&["release-notes"]);
        let (plan, _) = run(dir.path(), Command::Deploy, &[&graph]);
        assert!(plan.targets.is_empty(), "{:?}", plan.targets);
        assert_eq!(plan.widened[0].scope, "//...");
    }

    #[test]
    fn bzl_change_selects_loading_package_and_rdeps() {
        let dir = repo();
        let root = dir.path();
        write(root, "defs.bzl", "x = 1\n").unwrap();
        write(root, "a/BUILD.bazel", "load(\"//:defs.bzl\", \"x\")\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "defs"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["branch", "--force", "main"]).unwrap());
        write(root, "defs.bzl", "x = 2\n").unwrap();
        let graph = graph();
        let (plan, runner) = run(root, Command::Build, &[&graph]);
        assert_eq!(plan.changed_files, ["defs.bzl"]);
        assert_eq!(
            plan.targets,
            ["//a:android", "//a:lib", "//a:ruby", "//a:t"]
        );
        assert_eq!(plan.widened.len(), 1);
        assert_eq!(plan.widened[0].scope, "//a:all");
        let summary = plan.summary();
        assert!(
            summary.contains("widened to //a:all (loads defs.bzl)"),
            "{summary}"
        );
        assert!(!summary.contains("//..."), "{summary}");
        assert_eq!(
            plan.json(Command::Build)["widened"],
            json!([{"scope": "//a:all", "reason": "loads defs.bzl"}])
        );
        let expressions = runner.expressions.borrow();
        assert_eq!(expressions.len(), 1);
        assert!(
            expressions
                .iter()
                .all(|expression| !expression.contains("rbuildfiles")),
            "{expressions:?}"
        );
    }

    #[test]
    fn scl_change_selects_loading_package_and_rdeps() {
        let dir = repo();
        let root = dir.path();
        write(root, "defs.scl", "x = 1\n").unwrap();
        write(root, "a/BUILD.bazel", "load(\"//:defs.scl\", \"x\")\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "defs"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["branch", "--force", "main"]).unwrap());
        write(root, "defs.scl", "x = 2\n").unwrap();
        let graph = graph();
        let (plan, runner) = run(root, Command::Build, &[&graph]);
        assert_eq!(plan.changed_files, ["defs.scl"]);
        assert_eq!(
            plan.targets,
            ["//a:android", "//a:lib", "//a:ruby", "//a:t"]
        );
        assert_eq!(plan.widened.len(), 1);
        assert_eq!(plan.widened[0].scope, "//a:all");
        let summary = plan.summary();
        assert!(
            summary.contains("widened to //a:all (loads defs.scl)"),
            "{summary}"
        );
        assert!(!summary.contains("//..."), "{summary}");
        assert_eq!(
            plan.json(Command::Build)["widened"],
            json!([{"scope": "//a:all", "reason": "loads defs.scl"}])
        );
        let expressions = runner.expressions.borrow();
        assert_eq!(expressions.len(), 1);
        assert!(
            expressions
                .iter()
                .all(|expression| !expression.contains("rbuildfiles")),
            "{expressions:?}"
        );
    }

    #[test]
    fn build_file_edit_selects_its_package_and_rdeps() {
        let dir = repo();
        let root = dir.path();
        write(root, "a/BUILD.bazel", "filegroup(name = \"extra\")\n").unwrap();
        let graph = graph();
        let (plan, _) = run(root, Command::Build, &[&graph]);
        assert_eq!(plan.changed_files, ["a/BUILD.bazel"]);
        assert_eq!(
            plan.targets,
            ["//a:android", "//a:lib", "//a:ruby", "//a:t"]
        );
        assert_eq!(
            plan.json(Command::Build)["widened"],
            json!([{"scope": "//a:all", "reason": "build file a/BUILD.bazel"}])
        );
        let summary = plan.summary();
        assert!(
            summary.contains("widened to //a:all (build file a/BUILD.bazel)"),
            "{summary}"
        );
        assert!(!summary.contains("//..."), "{summary}");
        let (plan_17, _) = run(root, Command::Test, &[&graph]);
        assert_eq!(plan_17.targets, ["//a:t"]);
    }

    fn fixture_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        drop(
            dx_test_scratch::git(root, root, &["init", "--quiet", "--initial-branch=main"])
                .unwrap(),
        );
        write(root, "MODULE.bazel", "module(name = \"rules_dx\")\n").unwrap();
        write(
            root,
            ".bazelignore",
            "go/tests/consumer\nlua/tests/consumer\n",
        )
        .unwrap();
        for lang in ["go", "lua"] {
            write(root, &format!("{lang}/lang.json"), "{}\n").unwrap();
            write(root, &format!("{lang}/tests/consumer/BUILD.bazel"), "").unwrap();
        }
        write(root, "lua/tests/consumer/hello.lua", "print(1)\n").unwrap();
        write(root, "tools/testing/consumer/BUILD.bazel", "").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "base"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "-b", "topic"]).unwrap());
        dir
    }

    fn fixture_graph(snapshots: bool) -> String {
        let fixtures = "@dx_consumer_fixtures//";
        let snapshot = |file: &str| {
            if snapshots {
                vec![format!("{fixtures}:{file}")]
            } else {
                Vec::new()
            }
        };
        let rules = [
            json!({"name": "//tools/testing/consumer:go_consumer_test", "ruleClass": "rust_test", "ruleInput": snapshot("go.json")}),
            json!({"name": "//tools/testing/consumer:lua_consumer_test", "ruleClass": "rust_test", "ruleInput": snapshot("lua.json")}),
            json!({"name": "//tools/testing/consumer:in_graph_guard_test", "ruleClass": "rust_test", "ruleInput": snapshot("consumer.json")}),
            json!({"name": "//tools/testing/consumer:lib_test", "ruleClass": "rust_test", "ruleInput": []}),
        ];
        rules
            .iter()
            .map(|rule| json!({"type": "RULE", "rule": rule}).to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_consumer_fixture_edit_selects_the_tests_that_read_its_snapshot() {
        let dir = fixture_repo();
        let root = dir.path();
        write(root, "lua/tests/consumer/hello.lua", "print(2)\n").unwrap();
        let graph = fixture_graph(true);
        let (plan, _) = run(root, Command::Test, &[&graph]);
        assert_eq!(plan.changed_files, ["lua/tests/consumer/hello.lua"]);
        assert_eq!(
            plan.targets,
            [
                "//tools/testing/consumer:in_graph_guard_test",
                "//tools/testing/consumer:lua_consumer_test",
            ]
        );
        assert_eq!(
            plan.json(Command::Test)["widened"][0]["reason"],
            json!("consumer fixture lua/tests/consumer/hello.lua")
        );
    }

    #[test]
    fn a_consumer_fixture_no_rule_reads_widens_to_the_repository() {
        let dir = fixture_repo();
        let root = dir.path();
        write(root, "lua/tests/consumer/hello.lua", "print(2)\n").unwrap();
        let graph = fixture_graph(false);
        let (plan, _) = run(root, Command::Test, &[&graph]);
        assert_eq!(plan.targets, ["//..."]);
        assert_eq!(
            plan.json(Command::Test)["widened"],
            json!([{
                "scope": "//...",
                "reason": "consumer fixture lua/tests/consumer/hello.lua, and no rule reads its snapshot",
            }])
        );
    }

    #[test]
    fn an_unowned_file_under_a_package_without_rules_widens_to_the_repository() {
        let dir = repo();
        let root = dir.path();
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "main"]).unwrap());
        write(root, "vendored/BUILD.bazel", "").unwrap();
        write(root, "vendored/notes.txt", "a\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "vendored"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "-B", "topic"]).unwrap());
        write(root, "vendored/notes.txt", "b\n").unwrap();
        let graph = graph();
        let (plan, _) = run(root, Command::Test, &[&graph]);
        assert_eq!(plan.targets, ["//..."]);
        assert_eq!(
            plan.json(Command::Test)["widened"],
            json!([{
                "scope": "//...",
                "reason": "unowned vendored/notes.txt, and no rule is in //vendored/...",
            }])
        );
    }

    #[test]
    fn a_change_only_under_an_excluded_package_selects_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        drop(
            dx_test_scratch::git(root, root, &["init", "--quiet", "--initial-branch=main"])
                .unwrap(),
        );
        write(root, "MODULE.bazel", "module(name = \"x\")\n").unwrap();
        write(
            root,
            "dx.toml",
            "schema_version = 1\n[scope]\nexclude = [\"//a/...\"]\n",
        )
        .unwrap();
        write(root, "a/BUILD.bazel", "").unwrap();
        write(root, "a/a.txt", "a\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "base"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "-b", "topic"]).unwrap());
        write(root, "a/a.txt", "changed\n").unwrap();
        let graph = graph();
        for command in [Command::Build, Command::Test, Command::Check, Command::Lint] {
            let (plan, runner) = run(root, command, &[&graph]);
            assert!(plan.targets.is_empty(), "{command:?}: {:?}", plan.targets);
            assert!(plan.tests.is_empty(), "{command:?}");
            assert_eq!(runner.expressions.borrow().len(), 1, "no tests query");
        }
    }

    #[test]
    fn tests_come_from_the_graph_and_check_adds_a_test_list() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = graph();
        let (plan, runner) = run(dir.path(), Command::Test, &[&graph]);
        assert_eq!(plan.targets, ["//a:t"]);
        assert_eq!(runner.expressions.borrow().len(), 1, "only the graph query");

        let (plan_16, runner_2) = run(dir.path(), Command::Check, &[&graph]);
        assert_eq!(plan_16.targets, ["//a:lib", "//a:t"]);
        assert_eq!(plan_16.tests, ["//a:t"]);
        assert_eq!(
            runner_2.expressions.borrow().len(),
            1,
            "only the graph query"
        );
    }

    #[test]
    fn check_scopes_generate_to_changed_packages_and_format_to_owners() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = graph();
        let (plan, _) = run(dir.path(), Command::Check, &[&graph]);
        assert_eq!(plan.targets, ["//a:lib", "//a:t"]);
        assert_eq!(plan.generate, ["//a:all"]);
        assert_eq!(plan.format, ["//a:lib"]);
    }

    #[test]
    fn format_selects_owners_and_lint_adds_their_direct_users() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let (plan, _) = run(dir.path(), Command::Format, &[&graph()]);
        assert_eq!(plan.targets, ["//a:lib"]);
        let (plan_15, _) = run(dir.path(), Command::Lint, &[&graph()]);
        assert_eq!(plan_15.targets, ["//a:lib", "//a:t"]);
        let (plan_14, _) = run(dir.path(), Command::Typecheck, &[&graph()]);
        assert_eq!(plan_14.targets, ["//a:lib", "//a:t"]);
    }

    fn rules_graph(rules: &[Value]) -> String {
        rules
            .iter()
            .map(|rule| json!({"type": "RULE", "rule": rule}).to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn check_lints_a_changed_library_and_its_direct_dependents_and_typechecks_all_users() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = rules_graph(&[
            json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
            json!({"name": "//a:unit", "ruleClass": "rust_test", "ruleInput": ["//a:lib"],
                "attribute": [{"name": "crate", "stringValue": "//a:lib"}]}),
            json!({"name": "//a:bin", "ruleInput": ["//a:lib"]}),
            json!({"name": "//a:t", "ruleClass": "sh_test", "ruleInput": ["//a:bin"]}),
        ]);
        let (plan, _) = run(dir.path(), Command::Check, &[&graph]);
        assert_eq!(plan.targets, ["//a:bin", "//a:lib", "//a:t", "//a:unit"]);
        assert_eq!(plan.tests, ["//a:t", "//a:unit"]);
        assert_eq!(plan.format, ["//a:lib", "//a:unit"]);
        assert_eq!(plan.lint, ["//a:bin", "//a:lib", "//a:unit"]);
        let (plan_13, _) = run(dir.path(), Command::Lint, &[&graph]);
        assert_eq!(plan_13.targets, ["//a:bin", "//a:lib", "//a:unit"]);
    }

    #[test]
    fn closure_lint_scope_reaches_users_two_hops_from_a_change() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = rules_graph(&[
            json!({"name": "//a:a", "ruleInput": ["//a:a.txt"]}),
            json!({"name": "//b:b", "ruleInput": ["//a:a"]}),
            json!({"name": "//c:c", "ruleInput": ["//b:b"]}),
        ]);
        let (plan, _) = run(dir.path(), Command::Lint, &[&graph]);
        assert_eq!(plan.targets, ["//a:a", "//b:b"]);
        let (plan_12, _) = run_linting(dir.path(), Command::Lint, LintScope::Dependents, &[&graph]);
        assert_eq!(plan_12.targets, ["//a:a", "//b:b", "//c:c"]);
        let (plan_11, _) = run(dir.path(), Command::Check, &[&graph]);
        assert_eq!(plan_11.lint, ["//a:a", "//b:b"]);
        let (plan_10, _) =
            run_linting(dir.path(), Command::Check, LintScope::Dependents, &[&graph]);
        assert_eq!(plan_10.format, ["//a:a"]);
        assert_eq!(plan_10.lint, ["//a:a", "//b:b", "//c:c"]);
        assert_eq!(plan_10.targets, ["//a:a", "//b:b", "//c:c"]);
    }

    fn quality_graph() -> String {
        rules_graph(&[
            json!({"name": "//lib:shared", "ruleClass": "rust_library", "ruleInput": ["//a:a.txt"]}),
            json!({"name": "//lib:shared_test", "ruleClass": "rust_test", "ruleInput": ["//lib:shared"],
                "attribute": [{"name": "crate", "stringValue": "//lib:shared"}]}),
            json!({"name": "//app:leaf", "ruleClass": "rust_library",
                "ruleInput": ["//a:b.txt", "//lib:shared"]}),
            json!({"name": "//app:leaf_test", "ruleClass": "rust_test", "ruleInput": ["//app:leaf"],
                "attribute": [{"name": "crate", "stringValue": "//app:leaf"}]}),
            json!({"name": "//app:bin", "ruleClass": "rust_binary", "ruleInput": ["//app:leaf"]}),
            json!({"name": "//app:srcs", "ruleClass": "filegroup",
                "ruleInput": ["//a:a.txt", "//a:b.txt"]}),
            json!({"name": "//docs:api", "ruleClass": "starlark_doc_extract", "ruleInput": ["//app:srcs"]}),
            json!({"name": "//app:stamp", "ruleClass": "genrule", "ruleInput": ["//app:srcs"]}),
            json!({"name": "//app:stamp_test", "ruleClass": "sh_test", "ruleInput": ["//app:stamp"]}),
            json!({"name": "//app:suite", "ruleClass": "test_suite", "ruleInput": ["//app:leaf_test"]}),
        ])
    }

    #[test]
    fn quality_scopes_skip_rules_that_cannot_report_while_tests_keep_them() {
        let graph = quality_graph();
        let leaf_format = ["//app:leaf", "//app:leaf_test", "//app:stamp_test"];
        let leaf_closure = [
            "//app:bin",
            "//app:leaf",
            "//app:leaf_test",
            "//app:stamp_test",
        ];
        let shared_format = ["//app:stamp_test", "//lib:shared", "//lib:shared_test"];
        let shared_direct = [
            "//app:leaf",
            "//app:stamp_test",
            "//lib:shared",
            "//lib:shared_test",
        ];
        let shared_closure = [
            "//app:bin",
            "//app:leaf",
            "//app:leaf_test",
            "//app:stamp_test",
            "//lib:shared",
            "//lib:shared_test",
        ];
        let leaf_tests = ["//app:leaf_test", "//app:stamp_test"];
        let shared_tests = ["//app:leaf_test", "//app:stamp_test", "//lib:shared_test"];
        let cases = [
            Case {
                changed: "a/b.txt",
                format: &leaf_format,
                lint: &leaf_closure,
                scope: LintScope::DirectUsers,
                tests: &leaf_tests,
                typecheck: &leaf_closure,
            },
            Case {
                changed: "a/b.txt",
                format: &leaf_format,
                lint: &leaf_closure,
                scope: LintScope::Dependents,
                tests: &leaf_tests,
                typecheck: &leaf_closure,
            },
            Case {
                changed: "a/a.txt",
                format: &shared_format,
                lint: &shared_direct,
                scope: LintScope::DirectUsers,
                tests: &shared_tests,
                typecheck: &shared_closure,
            },
            Case {
                changed: "a/a.txt",
                format: &shared_format,
                lint: &shared_closure,
                scope: LintScope::Dependents,
                tests: &shared_tests,
                typecheck: &shared_closure,
            },
        ];
        for Case {
            changed,
            scope,
            format,
            lint,
            typecheck,
            tests,
        } in cases
        {
            let dir = repo();
            write(dir.path(), changed, "changed\n").unwrap();
            let (plan, _) = run_linting(dir.path(), Command::Check, scope, &[&graph]);
            assert_eq!(plan.format, format, "{changed} {scope:?}");
            assert_eq!(plan.lint, lint, "{changed} {scope:?}");
            assert_eq!(plan.typecheck, typecheck, "{changed} {scope:?}");
            assert_eq!(plan.tests, tests, "{changed} {scope:?}");
            assert!(
                plan.targets.contains(&"//docs:api".to_owned()),
                "{:?}",
                plan.targets
            );
            let (standalone, _) = run(dir.path(), Command::Typecheck, &[&graph]);
            assert_eq!(standalone.targets, typecheck, "{changed}");
        }
    }

    #[test]
    fn check_and_lint_select_nothing_to_lint_when_every_owner_is_manual() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let manual = json!([{"name": "tags", "stringListValue": ["manual"]}]);
        let graph = rules_graph(&[
            json!({"name": "//a:hand", "ruleInput": ["//a:a.txt"], "attribute": manual}),
            json!({"name": "//a:mid", "ruleInput": ["//a:hand"], "attribute": manual}),
            json!({"name": "//a:bin", "ruleInput": ["//a:mid"]}),
        ]);
        let (plan, _) = run(dir.path(), Command::Check, &[&graph]);
        assert_eq!(plan.targets, ["//a:bin"]);
        assert!(plan.format.is_empty(), "{:?}", plan.format);
        assert!(plan.lint.is_empty(), "{:?}", plan.lint);
        let (plan_9, _) = run(dir.path(), Command::Lint, &[&graph]);
        assert!(plan_9.empty(), "{:?}", plan_9.targets);
    }

    #[test]
    fn a_bazelrc_global_or_a_toolchain_widens_lint_and_tests() {
        let dir = repo();
        let root = dir.path();
        write(root, ".bazelrc", "build --extra_toolchains=//a:policy\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "policy"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["branch", "--force", "main"]).unwrap());
        write(root, "a/a.txt", "changed\n").unwrap();
        for (user, reason) in [
            (
                json!({"name": "//a:policy", "ruleInput": ["//a:lib"]}),
                "changed files reach //a:policy, which bazelrc flags use",
            ),
            (
                json!({"name": "//a:tc", "ruleClass": "toolchain", "ruleInput": ["//a:lib"]}),
                "changed files reach toolchain //a:tc",
            ),
        ] {
            let graph =
                rules_graph(&[json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}), user]);
            let (plan, _) = run(root, Command::Check, &[&graph]);
            assert_eq!(plan.widened[0].reason, reason);
            assert_eq!(plan.targets, ["//..."]);
            assert_eq!(plan.lint, ["//..."]);
            assert_eq!(plan.tests, ["//..."]);
            let (plan_8, _) = run(root, Command::Lint, &[&graph]);
            assert_eq!(plan_8.targets, ["//..."]);
            let (plan_7, _) = run(root, Command::Test, &[&graph]);
            assert_eq!(plan_7.targets, ["//..."]);
        }
    }

    #[test]
    fn an_aspect_tool_widens_lint_but_tests_stay_with_the_graph() {
        let dir = repo();
        let root = dir.path();
        write(
            root,
            "lint/aspect.bzl",
            "lint_aspect = aspect(attrs = {\"_tool\": attr.label(default = \"//a:tool\")})\n",
        )
        .unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "aspect"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["branch", "--force", "main"]).unwrap());
        write(root, "a/a.txt", "changed\n").unwrap();
        let graph = rules_graph(&[
            json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
            json!({"name": "//a:tool", "ruleInput": ["//a:lib"]}),
            json!({"name": "//a:tool_test", "ruleClass": "sh_test", "ruleInput": ["//a:tool"]}),
            json!({"name": "//b:other", "ruleInput": ["//b:b.txt"]}),
            json!({"name": "//b:other_test", "ruleClass": "sh_test", "ruleInput": ["//b:other"]}),
        ]);
        let aspects = ["//lint:aspect.bzl%lint_aspect".to_owned()];
        let run = |command| {
            run_with_aspects(root, command, LintScope::DirectUsers, &aspects, &[&graph]).0
        };
        let plan = run(Command::Test);
        assert_eq!(plan.targets, ["//a:tool_test"]);
        assert!(plan.widened.is_empty(), "{:?}", plan.widened);
        let plan_6 = run(Command::Build);
        assert_eq!(plan_6.targets, ["//a:lib", "//a:tool", "//a:tool_test"]);
        let plan_5 = run(Command::Check);
        assert_eq!(plan_5.tests, ["//a:tool_test"]);
        assert!(!plan_5.whole_repo);
        assert_eq!(plan_5.lint, ["//..."]);
        assert_eq!(plan_5.format, ["//..."]);
        assert_eq!(plan_5.targets, ["//..."]);
        assert_eq!(
            plan_5.widened,
            [WidenedScope {
                scope: "//...".to_owned(),
                reason: "changed files reach //a:tool, which aspects use".to_owned(),
                repos: Vec::new(),
            }]
        );
        let plan_4 = run(Command::Lint);
        assert_eq!(plan_4.targets, ["//..."]);
    }

    #[test]
    fn a_changed_quality_aspect_widens_only_the_rule_kinds_it_checks() {
        let rust_lint = "@rules_dx//rust/private/quality:rust.bzl%real_rust_lint_aspect";
        let python_lint = "@rules_dx//python/private/quality:python.bzl%real_python_lint_aspect";
        let rust = vec!["//rs:gen", "//rs:lib", "//rs:lib_test"];
        let python = vec!["//py:lib"];
        let cases = [
            (
                "rust/private/quality/rust_clippy.bzl",
                "kind('^(rust_library|rust_test) rule$', //...)",
                rust,
            ),
            (
                "python/private/quality/python.bzl",
                "kind('^(py_library) rule$', //...)",
                python,
            ),
        ];
        for (changed, scope, selected) in cases {
            let dir = repo();
            let root = dir.path();
            write(root, "MODULE.bazel", "module(name = \"rules_dx\")\n").unwrap();
            write(
                root,
                "rust/private/quality/rust.bzl",
                "load(\"//rust/private/quality:rust_clippy.bzl\", \"CLIPPY\")\n",
            )
            .unwrap();
            write(root, "rust/private/quality/rust_clippy.bzl", "CLIPPY = 1\n").unwrap();
            write(root, "python/private/quality/python.bzl", "PY = 1\n").unwrap();
            drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
            drop(
                dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "aspects"]).unwrap(),
            );
            drop(dx_test_scratch::git(root, root, &["branch", "--force", "main"]).unwrap());
            write(root, changed, "CHANGED = 1\n").unwrap();
            let graph = rules_graph(&[
                json!({"name": "//rs:lib", "ruleClass": "rust_library", "ruleInput": ["//rs:lib.rs"]}),
                json!({"name": "//rs:gen", "ruleClass": "rust_library", "ruleInput": ["//rs:gen_srcs"]}),
                json!({"name": "//rs:lib_test", "ruleClass": "rust_test", "ruleInput": ["//rs:lib", "//rs:test.rs"]}),
                json!({"name": "//rs:skipped", "ruleClass": "rust_library", "ruleInput": ["//rs:skipped.rs"], "attribute": [{"name": "tags", "stringListValue": ["manual"]}]}),
                json!({"name": "//py:lib", "ruleClass": "py_library", "ruleInput": ["//py:a.py"]}),
                json!({"name": "//sh:tool", "ruleClass": "sh_binary", "ruleInput": ["//sh:tool.sh"]}),
                json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
            ]);
            let aspects = [rust_lint.to_owned(), python_lint.to_owned()];
            for command in [Command::Lint, Command::Check] {
                let plan =
                    run_with_aspects(root, command, LintScope::DirectUsers, &aspects, &[&graph]).0;
                assert!(!plan.whole_repo, "{changed} {command:?}");
                assert_eq!(plan.targets, selected, "{changed} {command:?}");
                assert_eq!(
                    plan.widened,
                    [WidenedScope {
                        scope: scope.to_owned(),
                        reason: format!("aspect input {changed}"),
                        repos: Vec::new(),
                    }],
                    "{changed} {command:?}"
                );
                if command == Command::Check {
                    assert_eq!(plan.format, selected, "{changed}");
                    assert_eq!(plan.lint, selected, "{changed}");
                    assert_eq!(plan.typecheck, selected, "{changed}");
                }
            }
        }
    }

    #[test]
    fn a_changed_tool_config_selects_the_targets_whose_files_the_tool_checks() {
        let dir = repo();
        let root = dir.path();
        write(root, "MODULE.bazel", "module(name = \"rules_dx\")\n").unwrap();
        write(
            root,
            "rust/private/quality/rust.bzl",
            "real_rust_lint_aspect = aspect(attrs = {\"_config\": attr.label(default = \"//config:config_clippy\")})\n",
        )
        .unwrap();
        write(root, "config/BUILD.bazel", "").unwrap();
        write(root, "config/clippy.toml", "msrv = \"1.80\"\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "config"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["branch", "--force", "main"]).unwrap());
        write(root, "config/clippy.toml", "msrv = \"1.85\"\n").unwrap();
        let graph = rules_graph(&[
            json!({"name": "//config:clippy", "ruleClass": "clippy_config", "ruleInput": ["//config:clippy.toml"]}),
            json!({"name": "//config:config_clippy", "ruleClass": "label_flag", "ruleInput": ["//config:clippy"]}),
            json!({"name": "//rs:lib", "ruleClass": "rust_library", "ruleInput": ["//rs:lib.rs"]}),
            json!({"name": "//rs:gen_srcs", "ruleClass": "filegroup", "ruleInput": ["//rs:gen.rs"]}),
            json!({"name": "//rs:gen", "ruleClass": "rust_library", "ruleInput": ["//rs:gen_srcs"]}),
            json!({"name": "//rs:lib_test", "ruleClass": "rust_test", "ruleInput": ["//rs:lib", "//rs:test.rs"]}),
            json!({"name": "//rs:app", "ruleClass": "rust_binary", "ruleInput": ["//rs:lib"]}),
            json!({"name": "//rs:app_test", "ruleClass": "sh_test", "ruleInput": ["//rs:app"]}),
            json!({"name": "//rs:skipped", "ruleClass": "rust_library", "ruleInput": ["//rs:skipped.rs"], "attribute": [{"name": "tags", "stringListValue": ["manual"]}]}),
            json!({"name": "//py:lib", "ruleClass": "py_library", "ruleInput": ["//py:a.py"]}),
            json!({"name": "//sh:tool", "ruleClass": "sh_binary", "ruleInput": ["//sh:tool.sh"]}),
        ]);
        let aspects = ["@rules_dx//rust/private/quality:rust.bzl%real_rust_lint_aspect".to_owned()];
        let run = |command| {
            run_with_aspects(root, command, LintScope::DirectUsers, &aspects, &[&graph]).0
        };
        let owners = [
            "//config:clippy",
            "//rs:app",
            "//rs:gen",
            "//rs:lib",
            "//rs:lib_test",
        ];
        let users = [
            "//config:clippy",
            "//config:config_clippy",
            "//rs:app",
            "//rs:gen",
            "//rs:lib",
            "//rs:lib_test",
        ];
        let widened = [WidenedScope {
            scope: "rules that own or directly use .rs files".to_owned(),
            reason: "changed files reach //config:config_clippy, which aspects use".to_owned(),
            repos: Vec::new(),
        }];
        for command in [Command::Lint, Command::Check] {
            let plan = run(command);
            assert!(!plan.whole_repo, "{command:?}");
            assert_eq!(plan.targets, users, "{command:?}");
            assert_eq!(plan.widened, widened, "{command:?}");
        }
        let check = run(Command::Check);
        assert_eq!(check.lint, users);
        assert_eq!(check.typecheck, users);
        assert_eq!(check.format, owners);
        assert!(check.tests.is_empty(), "{:?}", check.tests);
        let test = run(Command::Test);
        assert!(test.targets.is_empty(), "{:?}", test.targets);
        assert!(test.widened.is_empty(), "{:?}", test.widened);
    }

    #[test]
    fn widened_aspects_keep_only_those_the_command_applies() {
        let first = |command| {
            registry::command_aspect_labels(command)
                .into_iter()
                .next()
                .expect("command applies aspects")
        };
        let (lint, format, docs, coverage) = (
            first(Command::Lint),
            first(Command::Format),
            first(Command::Docs),
            first(Command::Coverage),
        );
        let [env, codegen] = managed_aspects();
        let foreign = "//lint:aspect.bzl%lint_aspect".to_owned();
        let widening = |aspects: &[&String]| AspectWidening {
            reason: "aspect input core/shared.bzl".to_owned(),
            input: AspectInput::Code,
            aspects: aspects.iter().map(|label| (*label).clone()).collect(),
        };
        let all = widening(&[&lint, &format, &docs, &coverage, &env, &codegen, &foreign]);
        let cases = [
            (Command::Lint, vec![widening(&[&lint, &foreign])]),
            (Command::Format, vec![widening(&[&format, &foreign])]),
            (Command::Check, vec![widening(&[&lint, &format, &foreign])]),
            (Command::Docs, vec![widening(&[&docs, &foreign])]),
            (Command::Coverage, vec![widening(&[&coverage, &foreign])]),
            (Command::Test, vec![]),
        ];
        assert!(runs_aspects(Command::Coverage));
        for (command, kept) in cases {
            assert_eq!(
                aspects_run_by(command, vec![all.clone()]),
                kept,
                "{command:?}"
            );
        }
        for command in [Command::Lint, Command::Check] {
            assert_eq!(
                aspects_run_by(command, vec![widening(&[&docs, &env, &codegen])]),
                [],
                "{command:?}"
            );
        }
    }

    #[test]
    fn aspects_a_command_does_not_apply_do_not_widen_it_but_its_own_still_do() {
        let rust_lint = "@rules_dx//rust/private/quality:rust.bzl%real_rust_lint_aspect";
        let env = dx_env_plan::aspect_label("rules_dx");
        let env_file = env
            .strip_prefix("@rules_dx//")
            .and_then(|rest| rest.split_once('%'))
            .map(|(file, _)| file.replacen(':', "/", 1))
            .expect("env aspect label");
        let rust = vec!["//rs:lib"];
        let cases: [(&str, Vec<&str>, Vec<WidenedScope>); 2] = [
            (
                "core/shared.bzl",
                rust.clone(),
                vec![WidenedScope {
                    scope: "kind('^(rust_library) rule$', //...)".to_owned(),
                    reason: "aspect input core/shared.bzl".to_owned(),
                    repos: Vec::new(),
                }],
            ),
            ("core/env_only.bzl", Vec::new(), Vec::new()),
        ];
        for (changed, selected, widened) in cases {
            let dir = repo();
            let root = dir.path();
            write(root, "MODULE.bazel", "module(name = \"rules_dx\")\n").unwrap();
            write(
                root,
                "rust/private/quality/rust.bzl",
                "load(\"//core:shared.bzl\", \"S\")\n",
            )
            .unwrap();
            write(
                root,
                &env_file,
                "load(\"//core:shared.bzl\", \"S\")\nload(\"//core:env_only.bzl\", \"E\")\n",
            )
            .unwrap();
            write(root, "core/shared.bzl", "S = 1\n").unwrap();
            write(root, "core/env_only.bzl", "E = 1\n").unwrap();
            drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
            drop(
                dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "aspects"]).unwrap(),
            );
            drop(dx_test_scratch::git(root, root, &["branch", "--force", "main"]).unwrap());
            write(root, changed, "CHANGED = 1\n").unwrap();
            let graph = rules_graph(&[
                json!({"name": "//rs:lib", "ruleClass": "rust_library", "ruleInput": ["//rs:lib.rs"]}),
                json!({"name": "//py:lib", "ruleClass": "py_library", "ruleInput": ["//py:a.py"]}),
            ]);
            let aspects = [rust_lint.to_owned(), env.clone()];
            for command in [Command::Lint, Command::Check] {
                let answers: &[&str] = if selected.is_empty() { &[] } else { &[&graph] };
                let plan =
                    run_with_aspects(root, command, LintScope::DirectUsers, &aspects, answers).0;
                assert!(!plan.whole_repo, "{changed} {command:?}");
                assert_eq!(plan.targets, selected, "{changed} {command:?}");
                assert_eq!(plan.widened, widened, "{changed} {command:?}");
            }
        }
    }

    #[test]
    fn check_widened_to_everything_keeps_generate_and_format_repo_wide() {
        let dir = repo();
        write(dir.path(), "MODULE.bazel", "module(name = \"changed\")\n").unwrap();
        let (plan, _) = run(dir.path(), Command::Check, &[]);
        assert_eq!(plan.targets, ["//..."]);
        assert_eq!(plan.generate, ["//..."]);
        assert_eq!(plan.format, ["//..."]);
        assert_eq!(plan.lint, ["//..."]);
    }

    #[test]
    fn json_reports_whole_repo_only_when_every_target_is_selected() {
        let dir = repo();
        write(dir.path(), "MODULE.bazel", "module(name = \"changed\")\n").unwrap();
        for command in [Command::Check, Command::Build] {
            let (plan, _) = run(dir.path(), command, &[]);
            assert_eq!(plan.json(command)["whole_repo"], json!(true), "{command:?}");
        }
        let (mut plan, _) = run(dir.path(), Command::Check, &[]);
        narrow_to_scope(&mut plan, &["//a/...".to_owned()]);
        assert_eq!(plan.json(Command::Check)["whole_repo"], json!(false));
        let dir_3 = repo();
        write(dir_3.path(), "a/a.txt", "changed\n").unwrap();
        let (plan_3, _) = run(dir_3.path(), Command::Check, &[&graph()]);
        assert_eq!(plan_3.json(Command::Check)["whole_repo"], json!(false));
    }

    fn resolved(root: &Path, words: &[&str], answers: &[&str]) -> AffectedPlan {
        let invocation = args::parse(&cli::strings(words)).expect("parses");
        let runner = GitRunner::new(answers);
        let plan = resolve_plan(&invocation, root, &runner, &mut Vec::new(), false).expect("plan");
        assert!(runner.bazel.borrow().is_empty(), "unused bazel answers");
        plan
    }

    fn repo_with_whole_repo_tests() -> tempfile::TempDir {
        let dir = repo();
        let root = dir.path();
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "main"]).unwrap());
        write(
            root,
            "dx.toml",
            "schema_version = 1\n\n[affected]\nwhole_repo_tests = \"//:smoke\"\n",
        )
        .unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "config"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "-B", "topic"]).unwrap());
        dir
    }

    #[test]
    fn whole_repo_tests_replace_every_test_when_every_target_is_selected() {
        let dir = repo_with_whole_repo_tests();
        write(dir.path(), "MODULE.bazel", "module(name = \"changed\")\n").unwrap();
        for words in [
            &["check", "--affected"][..],
            &["check", "--affected", "--coverage"][..],
        ] {
            let plan = resolved(dir.path(), words, &[]);
            assert_eq!(plan.targets, ["//..."], "{words:?}");
            assert_eq!(plan.lint, ["//..."], "{words:?}");
            assert_eq!(plan.tests, ["//:smoke"], "{words:?}");
            assert_eq!(plan.coverage_tests, None, "{words:?}");
            assert_eq!(plan.fallback.as_deref(), Some("//:smoke"), "{words:?}");
        }
        for command in ["test", "coverage"] {
            let plan = resolved(dir.path(), &[command, "--affected"], &[]);
            assert_eq!(plan.targets, ["//:smoke"], "{command}");
        }
        let plan = resolved(dir.path(), &["build", "--affected"], &[]);
        assert_eq!(plan.targets, ["//..."]);
        assert_eq!(plan.fallback.as_deref(), Some("//:smoke"));
        let mut next = args::parse(&cli::strings(&["coverage"])).expect("parses");
        scope_handoff(
            &mut next,
            &resolved(dir.path(), &["coverage", "--affected"], &[]),
            dir.path(),
        );
        assert!(next.affected_handoff.expect("handoff").whole_repo_tests);
    }

    #[test]
    fn only_a_whole_repo_plan_discards_the_analysis_state_between_phases() {
        let discards = |plan: &AffectedPlan, root: &Path| {
            let mut next = args::parse(&cli::strings(&["check"])).expect("parses");
            scope_handoff(&mut next, plan, root);
            next.raw_bazel_options()
                .iter()
                .any(|option| option == "--notrack_incremental_state")
        };
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let (narrow, _) = run(dir.path(), Command::Check, &[&graph()]);
        assert!(!discards(&narrow, dir.path()));
        let dir_2 = repo();
        write(dir_2.path(), "MODULE.bazel", "module(name = \"changed\")\n").unwrap();
        let (whole, _) = run(dir_2.path(), Command::Check, &[]);
        assert!(whole.whole_repo);
        assert!(discards(&whole, dir_2.path()));
    }

    #[test]
    fn whole_repo_tests_leave_a_narrow_plan_alone() {
        let dir = repo_with_whole_repo_tests();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let plan = resolved(dir.path(), &["check", "--affected"], &[&graph()]);
        assert_eq!(plan.tests, ["//a:t"]);
        assert_eq!(plan.fallback, None);
        let plan_2 = resolved(dir.path(), &["test", "--affected"], &[&graph()]);
        assert_eq!(plan_2.targets, ["//a:t"]);
        assert_eq!(plan_2.fallback, None);
    }

    #[test]
    fn a_cached_rule_graph_resolves_from_files_and_a_miss_from_bazel() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
        let runner = GitRunner::new(&[&graph()]);
        let cached = PersistentGraphQuery::new(&runner);
        let resolve = || {
            resolve_plan(&invocation, dir.path(), &cached, &mut Vec::new(), false)
                .expect("plan")
                .json(Command::Test)
        };
        let cold = resolve();
        assert_eq!(cold["resolved_by"], json!("bazel"));
        let warm = resolve();
        assert_eq!(warm["resolved_by"], json!("files"));
        assert_eq!(warm["targets"], cold["targets"]);
        assert_eq!(runner.expressions.borrow().len(), 1);
    }

    #[test]
    fn check_json_reports_the_selected_tests() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = graph();
        let (plan, _) = run(dir.path(), Command::Check, &[&graph]);
        assert_eq!(plan.json(Command::Check)["tests"], json!(["//a:t"]));
    }

    #[test]
    fn resolving_line_uses_the_summary_base() {
        let base = "0123456789abcdef0123456789abcdef01234567";
        let line = resolving_line(base);
        assert_eq!(line, "dx: affected: resolving changes since 0123456789ab");
        let plan = AffectedPlan {
            base: base.to_owned(),
            changed_files: Vec::new(),
            coverage_tests: None,
            fallback: None,
            format: Vec::new(),
            generate: Vec::new(),
            graph: None,
            lint: Vec::new(),
            targets: Vec::new(),
            tests: Vec::new(),
            typecheck: Vec::new(),
            queried_bazel: false,
            unscoped: false,
            skipped_packages: Vec::new(),
            whole_repo: false,
            widened: Vec::new(),
        };
        assert!(
            plan.summary()
                .ends_with(&format!("since {}", short_base(base)))
        );
        assert!(line.ends_with(&short_base(base)));
    }

    #[test]
    fn manual_rules_are_not_selected() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = graph();
        let (plan, _) = run(dir.path(), Command::Build, &[&graph]);
        assert!(!plan.targets.contains(&"//a:m".to_owned()));
    }

    #[test]
    fn security_with_no_owned_targets_still_runs_the_secrets_scan() {
        let dir = repo();
        write(dir.path(), "a/key.txt", "secret\n").unwrap();
        let graph = graph();
        let (plan, _) = run(dir.path(), Command::Security, &[&graph]);
        assert!(plan.targets.is_empty(), "{:?}", plan.targets);
        assert!(!plan.empty());
    }

    #[test]
    fn security_with_no_changes_is_empty() {
        let dir = repo();
        let (plan, _) = run(dir.path(), Command::Security, &[]);
        assert!(plan.changed_files.is_empty(), "{:?}", plan.changed_files);
        assert!(!plan.unscoped);
        assert!(plan.empty());
    }

    #[test]
    fn json_reports_base_files_targets_and_widening() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = graph();
        let (plan, _) = run(dir.path(), Command::Build, &[&graph]);
        let value = plan.json(Command::Build);
        assert!(value.get("tests").is_none());
        assert_eq!(value["changed_files"], json!(["a/a.txt"]));
        assert_eq!(value["targets"], json!(["//a:lib", "//a:t"]));
        assert_eq!(value["widened"], json!([]));
        assert_eq!(value["base"].as_str().map(str::len), Some(40));
    }

    fn cargo_lock(serde: &str) -> String {
        format!(
            "version = 3\n\n[[package]]\nname = \"serde\"\nversion = \"{serde}\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n"
        )
    }

    fn bumped_cargo_lock() -> (tempfile::TempDir, &'static str) {
        let dir = repo();
        let root = dir.path();
        let lock = Ecosystem::Cargo.lockfiles()[0].as_str();
        write(
            root,
            "MODULE.bazel",
            &format!(
                "bazel_dep(name = \"rules_rs\", version = \"1.0\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(cargo_lock = \"//:{lock}\")\n"
            ),
        ).unwrap();
        let rules_rs = "module(name = \"rules_rs\")\n";
        let hash = dx_digest::sha256_hex(rules_rs.as_bytes());
        write(
            root,
            &format!("cache/content_addressable/sha256/{hash}/file"),
            rules_rs,
        )
        .unwrap();
        write(
            root,
            ".bazelrc",
            &format!("common --repository_cache={}/cache\n", root.display()),
        )
        .unwrap();
        write(
            root,
            "MODULE.bazel.lock",
            &json!({"registryFileHashes": {"https://bcr.bazel.build/modules/rules_rs/1.0/MODULE.bazel": hash}}).to_string(),
        )
        .unwrap();
        write(root, lock, &cargo_lock("1.0.1")).unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "crates"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["branch", "--force", "main"]).unwrap());
        write(root, lock, &cargo_lock("1.0.2")).unwrap();
        (dir, lock)
    }

    #[test]
    fn json_reports_the_crates_a_cargo_lock_update_selects() {
        let (dir, lock) = bumped_cargo_lock();
        let root = dir.path();
        let graph = [
            json!({"name": "//a:serde_user", "ruleInput": ["@@rules_rs++crate+crates//serde:serde"]}),
            json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        ]
        .iter()
        .map(|rule| json!({"type": "RULE", "rule": rule}).to_string())
        .collect::<Vec<_>>()
        .join("\n");
        let (plan, runner) = run(root, Command::Build, &[&graph]);
        assert_eq!(plan.changed_files, [lock]);
        assert_eq!(plan.targets, ["//a:serde_user"]);
        let serde = format!(
            "@{}//serde",
            dx_families::hub("cargo")
                .expect("setup.hubs entry cargo")
                .hub
        );
        assert_eq!(
            plan.json(Command::Build)["widened"],
            json!([{
                "scope": format!("rdeps(//..., {serde})"),
                "reason": format!("changed crates in {lock}"),
                "repos": [serde],
            }])
        );
        assert!(
            plan.summary().contains(&format!(
                "widened to rdeps(//..., {serde}) (changed crates in {lock})"
            )),
            "{}",
            plan.summary()
        );
        assert_eq!(*runner.expressions.borrow(), ["kind('rule', //...)"]);
    }

    #[test]
    fn check_lints_dependents_when_a_lock_update_changes_external_crates() {
        let (dir, _) = bumped_cargo_lock();
        let root = dir.path();
        write(root, "a/a.txt", "changed\n").unwrap();
        let graph = rules_graph(&[
            json!({"name": "//a:serde_user", "ruleInput": ["@@rules_rs++crate+crates//serde:serde"]}),
            json!({"name": "//a:lib", "ruleInput": ["//a:a.txt"]}),
        ]);
        let (plan, _) = run(root, Command::Check, &[&graph]);
        assert_eq!(plan.targets, ["//a:lib", "//a:serde_user"]);
        assert_eq!(plan.format, ["//a:lib"]);
        assert_eq!(plan.lint, ["//a:lib", "//a:serde_user"]);
    }

    #[test]
    fn scopes_narrow_the_affected_plan() {
        let labels = |items: &[&str]| -> Vec<String> {
            items.iter().map(|item| (*item).to_owned()).collect()
        };
        let mut plan = AffectedPlan {
            base: "b".to_owned(),
            changed_files: labels(&["svc/a.rs", "web/b.ts"]),
            coverage_tests: None,
            fallback: None,
            format: labels(&["//svc/api:lib", "//web:app"]),
            generate: labels(&["//svc/api:all", "//web:all", "//..."]),
            graph: None,
            lint: labels(&["//svc/api:lib", "//svc/api:test", "//web:app"]),
            targets: labels(&["//svc/api:lib", "//svc:bin", "//web:app"]),
            tests: labels(&["//svc/api:test", "//web:test"]),
            typecheck: labels(&["//svc/api:lib", "//svc:bin", "//web:app"]),
            queried_bazel: false,
            unscoped: false,
            skipped_packages: Vec::new(),
            whole_repo: false,
            widened: Vec::new(),
        };
        narrow_to_scope(&mut plan, &labels(&["//svc/api/...", "//svc:bin"]));
        assert_eq!(plan.targets, labels(&["//svc/api:lib", "//svc:bin"]));
        assert_eq!(plan.tests, labels(&["//svc/api:test"]));
        assert_eq!(plan.format, labels(&["//svc/api:lib"]));
        assert_eq!(plan.lint, labels(&["//svc/api:lib", "//svc/api:test"]));
        assert_eq!(plan.typecheck, labels(&["//svc/api:lib", "//svc:bin"]));
        assert_eq!(plan.generate, labels(&["//svc:all", "//svc/api/..."]));
        narrow_to_scope(&mut plan, &labels(&["//svc:bin"]));
        assert_eq!(plan.targets, labels(&["//svc:bin"]));
        assert!(plan.format.is_empty(), "{:?}", plan.format);
        assert!(plan.lint.is_empty(), "{:?}", plan.lint);
        assert!(!plan.empty());
        narrow_to_scope(&mut plan, &labels(&["//web/..."]));
        assert!(plan.empty());
    }

    #[test]
    fn exit_after_finish_keeps_the_code_or_reports_the_stdout_failure() {
        assert_eq!(exit_after_finish(0, Ok(())), 0i32);
        let broken = || Err(Error::from(ErrorKind::BrokenPipe));
        assert_eq!(exit_after_finish(0, broken()), dx_process::EXIT_BROKEN_PIPE);
        assert_eq!(exit_after_finish(3, broken()), 3i32);
    }

    #[test]
    fn injector_adds_affected_to_the_first_line_only() {
        let mut sink: Vec<u8> = Vec::new();
        {
            let mut injector = InjectAffected::new(&mut sink, json!({"base": "b"}));
            injector
                .write_all(b"{\"event\":\"command_started\"}\n{\"event\":\"x\"}\n")
                .expect("write");
            injector.finish().expect("finish");
        }
        let text = String::from_utf8(sink).expect("utf8");
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].contains("\"affected\":{\"base\":\"b\"}"));
        assert_eq!(lines[1], "{\"event\":\"x\"}");
    }

    fn drive(root: &Path, words: &[&str], answers: &[&str]) -> (i32, Vec<Value>, usize) {
        let invocation = args::parse(&cli::strings(words)).expect("parses");
        let mut padded = answers.to_vec();
        padded.extend(["", "", "", "", "", "", "", ""]);
        let query = GitRunner::new(&padded);
        let harness = Harness::new("plan-only");
        let runner = harness.runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = execute_affected(
            &invocation,
            Env {
                workspace: root,
                runner: &runner,
                query_runner: &query,
                temp_dir: &harness.temp,
                pid: 1,
                nonce: 1,
                out: &mut out,
                err: &mut err,
                ci: false,
                audit_today: None,
                actions: &harness.actions,
                proc_root: &harness.proc_root,
                edit_commit_json: None,
            },
        );
        let events = String::from_utf8(out)
            .expect("utf8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("json event"))
            .collect();
        let runs = runner.build_argv.borrow().len();
        (code, events, runs)
    }

    fn plan_only_matches_the_started_event_of_the_build(
        root: &Path,
        command: &str,
        answers: &[&str],
    ) -> usize {
        let listed = ["--affected", "--output=json"];
        let old = [command, listed[0], listed[1], "--", "--nobuild"];
        let new = [command, listed[0], listed[1], "--plan-only"];
        let (_, built, _) = drive(root, &old, answers);
        let (code, planned, runs) = drive(root, &new, answers);
        assert_eq!(code, 0i32);
        assert_eq!(runs, 0, "plan-only must not invoke the build tool");
        assert_eq!(planned.first(), built.first(), "{command}");
        assert_eq!(
            planned.last().and_then(|event| event["event"].as_str()),
            Some("command_finished")
        );
        assert_eq!(planned.len(), 2);
        assert!(planned[0]["affected"].is_object());
        runs
    }

    #[test]
    fn plan_only_emits_the_started_event_of_a_whole_repo_plan() {
        let dir = repo();
        write(dir.path(), "MODULE.bazel", "module(name = \"changed\")\n").unwrap();
        for command in ["build", "test", "check"] {
            let _runs = plan_only_matches_the_started_event_of_the_build(dir.path(), command, &[]);
        }
    }

    #[test]
    fn plan_only_emits_the_started_event_of_a_fallback_plan() {
        let dir = repo_with_whole_repo_tests();
        write(dir.path(), "MODULE.bazel", "module(name = \"changed\")\n").unwrap();
        for command in ["build", "test", "check"] {
            let _runs = plan_only_matches_the_started_event_of_the_build(dir.path(), command, &[]);
        }
        let (_, planned, _) = drive(
            dir.path(),
            &["build", "--affected", "--output=json", "--plan-only"],
            &[],
        );
        assert_eq!(planned[0]["affected"]["targets"], json!(["//..."]));
    }

    #[test]
    fn plan_only_emits_the_started_event_of_a_widened_plan() {
        let dir = repo();
        let root = dir.path();
        write(root, "defs.bzl", "x = 1\n").unwrap();
        write(root, "a/BUILD.bazel", "load(\"//:defs.bzl\", \"x\")\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "defs"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["branch", "--force", "main"]).unwrap());
        write(root, "defs.bzl", "x = 2\n").unwrap();
        let graph = graph();
        let _runs = plan_only_matches_the_started_event_of_the_build(root, "build", &[&graph]);
        let (_, planned, _) = drive(
            root,
            &["build", "--affected", "--output=json", "--plan-only"],
            &[&graph],
        );
        assert_eq!(
            planned[0]["affected"]["widened"],
            json!([{"scope": "//a:all", "reason": "loads defs.bzl"}])
        );
    }

    #[test]
    fn plan_only_emits_the_started_event_of_a_narrow_plan() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let graph = graph();
        let _runs =
            plan_only_matches_the_started_event_of_the_build(dir.path(), "build", &[&graph]);
    }

    #[test]
    fn plan_only_emits_the_started_event_of_an_empty_plan() {
        let dir = repo();
        for command in ["build", "test", "check"] {
            let _runs = plan_only_matches_the_started_event_of_the_build(dir.path(), command, &[]);
        }
    }

    #[test]
    fn plan_only_text_of_an_empty_plan_leaves_stdout_empty() {
        let dir = repo();
        let (code, out, err) = empty_exit(dir.path(), &["build", "--affected", "--plan-only"]);
        assert_eq!(code, 0i32);
        assert_eq!(out, "");
        assert_eq!(err, "no affected targets\n");
    }

    #[test]
    fn plan_only_text_lists_the_targets_without_building() {
        let dir = repo();
        write(dir.path(), "a/a.txt", "changed\n").unwrap();
        let invocation =
            args::parse(&cli::strings(&["build", "--affected", "--plan-only"])).expect("parses");
        let (plan, _) = run(dir.path(), Command::Build, &[&graph()]);
        let mut out = Vec::new();
        assert_eq!(list_plan(&invocation, &plan, &mut out), 0i32);
        assert_eq!(
            String::from_utf8(out).expect("utf8"),
            format!("{}\n", plan.targets.join("\n"))
        );
    }

    fn nested_repo(module: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        drop(
            dx_test_scratch::git(root, root, &["init", "--quiet", "--initial-branch=main"])
                .unwrap(),
        );
        write(root, "sub/MODULE.bazel", module).unwrap();
        write(root, "sub/a/BUILD.bazel", "").unwrap();
        write(root, "sub/a/a.txt", "a\n").unwrap();
        write(root, "frontend/x.ts", "x\n").unwrap();
        write(root, "lib/MODULE.bazel", "module(name = \"lib\")\n").unwrap();
        write(root, "lib/l.txt", "l\n").unwrap();
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "base"]).unwrap());
        drop(dx_test_scratch::git(root, root, &["checkout", "--quiet", "-b", "topic"]).unwrap());
        let workspace = root.join("sub");
        (dir, workspace)
    }

    #[test]
    fn workspace_below_the_git_root_maps_changes_without_widening() {
        let (dir, workspace) = nested_repo("module(name = \"x\")\n");
        write(dir.path(), "sub/a/a.txt", "changed\n").unwrap();
        let graph = graph();
        let (plan, _) = run(&workspace, Command::Build, &[&graph]);
        assert_eq!(plan.changed_files, ["a/a.txt"]);
        assert!(plan.widened.is_empty(), "{:?}", plan.widened);
    }

    #[test]
    fn changes_outside_a_nested_workspace_select_nothing() {
        let (dir, workspace) = nested_repo("module(name = \"x\")\n");
        write(dir.path(), "frontend/x.ts", "changed\n").unwrap();
        write(dir.path(), "frontend/new.ts", "new\n").unwrap();
        let (plan, runner) = run(&workspace, Command::Test, &[]);
        assert!(plan.empty());
        assert!(runner.expressions.borrow().is_empty());
    }

    #[test]
    fn a_query_that_cannot_start_exits_1_and_a_git_problem_exits_2() {
        let launch = PlanError::Resolve(dx_plan::resolve::ResolveError::QueryFailed {
            label: "graph".to_owned(),
            failure: dx_plan::resolve::QueryFailure::Launch {
                detail: "not found".to_owned(),
            },
        });
        let git = PlanError::Git("not inside a git work tree".to_owned());
        for (failure, want_code, want_exit) in [
            (launch, "query_launch_failed", 1i32),
            (git, "invalid_arguments", 2i32),
        ] {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let exit = report(&failure, OutputMode::Json, &mut out, &mut err);
            let text = String::from_utf8(out).expect("utf8");
            assert_eq!(exit, want_exit, "{text}");
            assert!(
                text.contains(&format!("\"code\":\"{want_code}\"")),
                "{text}"
            );
        }
    }

    #[test]
    fn local_path_override_change_outside_the_workspace_widens() {
        let (dir, workspace) = nested_repo(OVERRIDE);
        write(dir.path(), "lib/l.txt", "changed\n").unwrap();
        let (plan, _) = run(&workspace, Command::Test, &[]);
        assert_eq!(plan.targets, ["//..."]);
        assert_eq!(plan.widened[0].reason, "local_path_override ../lib/l.txt");
    }
}

use super::execute;
use super::umbrella::lint_commits;
use core::mem;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::load_graph;
use dx_adopt::lock_hubs;
use dx_exec_core::common::{
    Env, check_stdout_write, emit_built, emit_event, refusal, resolve_failed, set_field,
};
use dx_output::{FinishedCounts, OutputMode, command_finished, command_started};
use dx_plan::args::AffectedHandoff;
use dx_plan::args::{Command, Invocation, TagFilter};
use dx_plan::plan::registry;
use dx_plan::resolve::base::{PlanError, affected_base, since_base, whole_repo_tests};
use dx_plan::resolve::{
    AffectedSelection, AspectInput, AspectWidening, QueryRunner, RuleGraph, WidenedScope,
    collect_range, collect_working_tree, exclude, local_override_changes, resolve,
    resolve_affected,
};
use dx_process_core::capture;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io;
use std::io::Write;
use std::path::Path;

const SUMMARY_WIDENED_LIMIT: usize = 3;
const BAZEL_LOCK: &str = "MODULE.bazel.lock";
const BUILD_FILE_NAMES: [&str; 2] = ["BUILD.bazel", "BUILD"];

pub(crate) struct AffectedPlan {
    pub base: String,
    pub changed_files: Vec<String>,
    pub coverage_tests: Option<Vec<String>>,
    pub fallback: Option<String>,
    pub format: Vec<String>,
    pub generate: Vec<String>,
    pub graph: Option<RuleGraph>,
    pub lint: Vec<String>,
    pub queried_bazel: bool,
    pub skipped_packages: Vec<String>,
    pub targets: Vec<String>,
    pub tests: Vec<String>,
    pub typecheck: Vec<String>,
    pub unscoped: bool,
    pub whole_repo: bool,
    pub widened: Vec<WidenedScope>,
}

impl AffectedPlan {
    const fn empty(&self) -> bool {
        self.targets.is_empty() && !self.unscoped
    }

    fn json(&self, command: Command) -> Value {
        let widened: Vec<Value> = self
            .widened
            .iter()
            .map(|entry| {
                let mut value = json!({"scope": entry.scope, "reason": entry.reason});
                if !entry.repos.is_empty() {
                    set_field(&mut value, "repos", json!(entry.repos));
                }
                value
            })
            .collect();
        let mut value = json!({
            "base": self.base,
            "changed_files": self.changed_files,
            "targets": self.targets,
            "widened": widened,
            "whole_repo": self.whole_repo,
            "resolved_by": if self.queried_bazel { "bazel" } else { "files" },
        });
        if !self.skipped_packages.is_empty() {
            set_field(&mut value, "skipped_packages", json!(self.skipped_packages));
        }
        if command == Command::Check {
            set_field(&mut value, "tests", json!(self.tests));
            if let Some(coverage_tests) = self.coverage_tests.as_ref() {
                set_field(&mut value, "coverage_tests", json!(coverage_tests));
            }
        }
        value
    }

    fn skipped_warning(&self) -> Option<String> {
        (!self.skipped_packages.is_empty()).then(|| {
            format!(
                "dx: warning: skipped {} packages that fail to load: {}",
                self.skipped_packages.len(),
                self.skipped_packages.join(", ")
            )
        })
    }

    fn summary(&self) -> String {
        let base = short_base(&self.base);
        let mut widened: Vec<(bool, String)> = Vec::new();
        for entry in &self.widened {
            let item = (
                entry.scope != "//...",
                format!("{} ({})", entry.scope, entry.reason),
            );
            if !widened.contains(&item) {
                widened.push(item);
            }
        }
        widened.sort_by_key(|item| item.0);
        let widened_2: Vec<String> = widened.into_iter().map(|item| item.1).collect();
        let suffix = if widened_2.is_empty() {
            String::new()
        } else {
            let shown = widened_2
                .iter()
                .take(SUMMARY_WIDENED_LIMIT)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            match widened_2.len().saturating_sub(SUMMARY_WIDENED_LIMIT) {
                0 => format!("; widened to {shown}"),
                more => format!("; widened to {shown} and {more} more"),
            }
        };
        format!(
            "dx: affected: {} targets from {} changed files since {base}{suffix}",
            self.targets.len(),
            self.changed_files.len()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LintScope {
    Dependents,
    DirectUsers,
}

struct InjectAffected<'a> {
    affected: Value,
    done: bool,
    first: Vec<u8>,
    inner: &'a mut dyn Write,
}

impl<'a> InjectAffected<'a> {
    fn finish(&mut self) -> io::Result<()> {
        if !self.done && !self.first.is_empty() {
            self.done = true;
            let pending = mem::take(&mut self.first);
            self.inner.write_all(&pending)?;
        }
        Ok(())
    }

    fn new(inner: &'a mut dyn Write, affected: Value) -> Self {
        InjectAffected {
            affected,
            done: false,
            first: Vec::new(),
            inner,
        }
    }

    fn rewrite(&self, line: &[u8]) -> Vec<u8> {
        let Ok(Value::Object(mut event)) = serde_json::from_slice::<Value>(line) else {
            return line.to_vec();
        };
        if event.get("event").and_then(Value::as_str) != Some("command_started") {
            return line.to_vec();
        }
        drop(event.insert("affected".to_owned(), self.affected.clone()));
        serde_json::to_vec(&Value::Object(event)).unwrap_or_else(|_| line.to_vec())
    }
}

impl Write for InjectAffected<'_> {
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.done {
            return self.inner.write(buf);
        }
        match buf
            .iter()
            .position(|byte| *byte == b'\n')
            .and_then(|end| buf.split_at_checked(end))
        {
            None => self.first.extend_from_slice(buf),
            Some((head, rest)) => {
                self.first.extend_from_slice(head);
                let line = mem::take(&mut self.first);
                self.done = true;
                let mut rewritten = self.rewrite(&line);
                rewritten.push(b'\n');
                self.inner.write_all(&rewritten)?;
                self.inner
                    .write_all(rest.strip_prefix(b"\n").unwrap_or(rest))?;
            }
        }
        Ok(buf.len())
    }
}

fn short_base(base: &str) -> String {
    base.chars().take(12).collect()
}

fn resolving_line(base: &str) -> String {
    format!("dx: affected: resolving changes since {}", short_base(base))
}

const fn tests_only(command: Command) -> bool {
    matches!(command, Command::Test | Command::Coverage)
}

fn audit_owned(workspace: &Path, target: &str) -> bool {
    match dependency_sets::load(workspace) {
        Ok(Some(registry)) => !dependency_sets::owning_sets(&registry, target).is_empty(),
        _ => false,
    }
}

fn lint_scope(selection: &AffectedSelection, requested: LintScope) -> LintScope {
    if requested == LintScope::Dependents
        || selection
            .widened
            .iter()
            .any(|entry| !entry.repos.is_empty())
    {
        LintScope::Dependents
    } else {
        LintScope::DirectUsers
    }
}

fn scope_to_graph(
    plan: &mut AffectedPlan,
    selection: &mut AffectedSelection,
    command: Command,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    requested_lint: LintScope,
) -> Result<(), PlanError> {
    let secrets_scan = command == Command::Security;
    if selection.targets.is_empty() {
        plan.unscoped = secrets_scan;
        return Ok(());
    }
    let graph = selection
        .graph
        .take()
        .map_or_else(|| RuleGraph::load(workspace, runner, startup_options), Ok)?;
    let excludes = exclude::load(workspace)?;
    if command == Command::Deploy {
        let mut deployments = graph.deployments(&selection.targets);
        deployments.retain(|rule| !exclude::covered(&excludes, rule));
        plan.targets = deployments;
        return Ok(());
    }
    let mut rules = graph.affected(&selection.targets);
    rules.retain(|rule| !exclude::covered(&excludes, rule));
    let tests = if tests_only(command) || command == Command::Check {
        let mut tests = graph.affected_tests(&selection.targets, &rules);
        tests.retain(|test| !exclude::covered(&excludes, test));
        tests
    } else {
        Vec::new()
    };
    let quality = matches!(command, Command::Format | Command::Lint | Command::Check);
    let mut owners = if quality {
        graph.checked(graph.own_sources(&selection.targets))
    } else {
        Vec::new()
    };
    owners.retain(|rule| !exclude::covered(&excludes, rule));
    let checked = graph.checked(rules.clone());
    let mut lint = if quality && lint_scope(selection, requested_lint) == LintScope::Dependents {
        checked.clone()
    } else if quality {
        graph.checked(graph.own_sources_and_direct_users(&selection.targets))
    } else {
        Vec::new()
    };
    lint.retain(|rule| !exclude::covered(&excludes, rule));
    plan.targets = if tests_only(command) {
        tests.clone()
    } else if command == Command::Format {
        owners.clone()
    } else if command == Command::Lint {
        lint.clone()
    } else if command == Command::Typecheck {
        checked.clone()
    } else {
        rules
    };
    if command == Command::Check && !plan.targets.is_empty() {
        plan.tests = tests;
        plan.generate = generate_scope(workspace, &plan.changed_files);
        if plan.generate.is_empty() && plan.changed_files.iter().any(|file| file == BAZEL_LOCK) {
            plan.generate = dx_plan::plan::generate_package_scope(&plan.targets);
        }
        plan.format = owners;
        plan.lint = lint;
        plan.typecheck = checked;
    }
    if matches!(command, Command::Security | Command::License) {
        plan.targets.retain(|target| audit_owned(workspace, target));
        plan.unscoped = secrets_scan && plan.targets.is_empty();
    }
    plan.graph = Some(graph);
    Ok(())
}

pub(crate) fn plan(
    command: Command,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    aspect_labels: &[String],
    base: String,
    lint: LintScope,
) -> Result<AffectedPlan, PlanError> {
    let git = capture::git_program().to_path_buf();
    let mut changes = collect_range(&git, workspace, runner, &base, "HEAD")
        .map_err(|error| PlanError::Git(error.to_string()))?;
    changes.extend(
        collect_working_tree(&git, workspace, runner)
            .map_err(|error| PlanError::Git(error.to_string()))?,
    );
    let changes_2 = dx_adopt::dedupe_changes(changes);
    let overrides = local_override_changes(&git, workspace, runner, &base)
        .map_err(|error| PlanError::Git(error.to_string()))?;
    let mut changed_files: Vec<String> = overrides.clone();
    for change in &changes_2 {
        changed_files.push(change.path.clone());
        if let Some(from) = change.from.as_ref() {
            changed_files.push(from.clone());
        }
    }
    changed_files.sort();
    changed_files.dedup();
    let mut plan = AffectedPlan {
        base,
        changed_files,
        coverage_tests: None,
        fallback: None,
        format: Vec::new(),
        generate: Vec::new(),
        graph: None,
        lint: Vec::new(),
        targets: Vec::new(),
        tests: Vec::new(),
        typecheck: Vec::new(),
        queried_bazel: false,
        unscoped: false,
        skipped_packages: Vec::new(),
        whole_repo: false,
        widened: Vec::new(),
    };
    if changes_2.is_empty() && overrides.is_empty() {
        return Ok(plan);
    }
    if command == Command::Generate {
        plan.targets = generate_scope(workspace, &plan.changed_files);
        return Ok(plan);
    }
    let mut selection = if changes_2.is_empty() {
        AffectedSelection {
            targets: Vec::new(),
            widened: Vec::new(),
            aspect_widened: Vec::new(),
            graph: None,
        }
    } else {
        resolve_affected(
            &changes_2,
            workspace,
            runner,
            startup_options,
            aspect_labels,
            Some((git.as_path(), plan.base.as_str())),
        )?
    };
    widen_overrides(&mut selection, &overrides);
    if let Some(graph) = selection.graph.as_ref() {
        plan.skipped_packages = graph.unloaded_packages();
    }
    let aspect_widened = aspects_run_by(command, mem::take(&mut selection.aspect_widened));
    plan.widened.clone_from(&selection.widened);
    if command != Command::Deploy && selection.targets.iter().any(|target| target == "//...") {
        plan.widened.extend(
            aspect_widened
                .into_iter()
                .map(|widening| everything_for(widening.reason)),
        );
        whole_repo_plan(&mut plan, command, &mut selection);
        return Ok(plan);
    }
    scope_to_graph(
        &mut plan,
        &mut selection,
        command,
        workspace,
        runner,
        startup_options,
        lint,
    )?;
    if let Some(graph) = plan.graph.as_ref() {
        plan.skipped_packages = graph.unloaded_packages();
    }
    if !aspect_widened.is_empty() {
        if plan.graph.is_none() {
            plan.graph = selection.graph.take();
        }
        widen_aspect_scopes(
            &mut plan,
            command,
            aspect_widened,
            workspace,
            runner,
            startup_options,
        )?;
    }
    Ok(plan)
}

fn widen_overrides(selection: &mut AffectedSelection, overrides: &[String]) {
    for path in overrides {
        selection.widened.push(WidenedScope {
            scope: "//...".to_owned(),
            reason: format!("local_path_override {path}"),
            repos: Vec::new(),
        });
    }
    if !overrides.is_empty() {
        selection.targets = vec!["//...".to_owned()];
    }
}

fn whole_repo_plan(plan: &mut AffectedPlan, command: Command, selection: &mut AffectedSelection) {
    if command == Command::Check {
        plan.tests = vec!["//...".to_owned()];
        plan.generate = vec!["//...".to_owned()];
        plan.format = vec!["//...".to_owned()];
        plan.lint = vec!["//...".to_owned()];
        plan.typecheck = vec!["//...".to_owned()];
    }
    plan.targets = vec!["//...".to_owned()];
    plan.whole_repo = true;
    plan.graph = selection.graph.take();
}

fn runs_aspects(command: Command) -> bool {
    command == Command::Check || !registry::command_aspect_labels(command).is_empty()
}

fn aspects_run_by(command: Command, widened: Vec<AspectWidening>) -> Vec<AspectWidening> {
    if !runs_aspects(command) {
        return Vec::new();
    }
    let shipped = registry::all_aspect_labels();
    let applied = registry::command_aspect_labels(command);
    widened
        .into_iter()
        .filter_map(|mut widening| {
            widening
                .aspects
                .retain(|aspect| applied.contains(aspect) || !shipped.contains(aspect));
            (!widening.aspects.is_empty()).then_some(widening)
        })
        .collect()
}

fn everything_for(reason: String) -> WidenedScope {
    WidenedScope {
        scope: "//...".to_owned(),
        reason,
        repos: Vec::new(),
    }
}

fn file_marks(name: &str) -> [Option<String>; 2] {
    let extension = name
        .rsplit_once('.')
        .filter(|entry| {
            let stem = &entry.0;
            !stem.is_empty()
        })
        .map(|(_, extension)| format!(".{}", extension.to_ascii_lowercase()));
    [extension, Some(name.to_owned())]
}

fn aspect_marks(widened: &[AspectWidening]) -> Option<BTreeSet<String>> {
    let mut marks: BTreeSet<String> = BTreeSet::new();
    for aspect in widened.iter().flat_map(|widening| &widening.aspects) {
        marks.extend(registry::aspect_marks(aspect)?);
    }
    Some(marks)
}

fn reads_marked(marks: &BTreeSet<String>) -> impl Fn(&str) -> bool + '_ {
    |name| {
        file_marks(name)
            .into_iter()
            .flatten()
            .any(|mark| marks.contains(&mark))
    }
}

fn widen_aspect_scopes(
    plan: &mut AffectedPlan,
    command: Command,
    widened: Vec<AspectWidening>,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<(), PlanError> {
    let graph = plan
        .graph
        .take()
        .map_or_else(|| RuleGraph::load(workspace, runner, startup_options), Ok)?;
    let (tools, code): (Vec<AspectWidening>, Vec<AspectWidening>) = widened
        .into_iter()
        .partition(|widening| widening.input == AspectInput::Tool);
    let (Some(code_marks), Some(tool_marks)) = (aspect_marks(&code), aspect_marks(&tools)) else {
        plan.widened.extend(
            code.into_iter()
                .chain(tools)
                .map(|widening| everything_for(widening.reason)),
        );
        let everything = vec!["//...".to_owned()];
        if command == Command::Check {
            plan.format.clone_from(&everything);
            plan.lint.clone_from(&everything);
            plan.typecheck.clone_from(&everything);
        }
        plan.targets = everything;
        plan.graph = Some(graph);
        return Ok(());
    };
    let mut rules: Vec<String> = Vec::new();
    let kinds = graph.kinds_reading(reads_marked(&code_marks));
    if !kinds.is_empty() {
        let scope = format!(
            "kind('^({}) rule$', //...)",
            kinds
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("|")
        );
        plan.widened
            .extend(code.into_iter().map(|widening| WidenedScope {
                scope: scope.clone(),
                reason: widening.reason,
                repos: Vec::new(),
            }));
        rules.extend(graph.rules_of_kinds(&kinds));
    }
    let checkers = graph.file_owners_and_direct_users(reads_marked(&tool_marks));
    if !checkers.is_empty() {
        let scope = format!(
            "rules that own or directly use {} files",
            tool_marks
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        );
        plan.widened
            .extend(tools.into_iter().map(|widening| WidenedScope {
                scope: scope.clone(),
                reason: widening.reason,
                repos: Vec::new(),
            }));
        rules.extend(checkers);
    }
    if rules.is_empty() {
        plan.graph = Some(graph);
        return Ok(());
    }
    let excludes = exclude::load(workspace)?;
    let mut rules = graph.checked(rules);
    rules.retain(|rule| !exclude::covered(&excludes, rule));
    let scopes: &mut [&mut Vec<String>] = if command == Command::Check {
        &mut [
            &mut plan.targets,
            &mut plan.format,
            &mut plan.lint,
            &mut plan.typecheck,
        ]
    } else {
        &mut [&mut plan.targets]
    };
    for bucket in scopes {
        bucket.extend(rules.iter().cloned());
        bucket.sort();
        bucket.dedup();
    }
    plan.graph = Some(graph);
    Ok(())
}

fn under(path: &str, prefix: &str) -> bool {
    prefix.is_empty()
        || path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn gazelle_skips(workspace: &Path, ignores: &[String], file: &str) -> bool {
    if ignores.iter().any(|prefix| under(file, prefix)) {
        return true;
    }
    let mut dir = String::new();
    for part in file.split('/') {
        if lock_hubs::gazelle_excludes(workspace, &dir)
            .iter()
            .filter(|excluded| !excluded.contains(['*', '?', '[', '{']))
            .any(|excluded| under(file, excluded))
        {
            return true;
        }
        if !dir.is_empty() {
            dir.push('/');
        }
        dir.push_str(part);
    }
    false
}

fn crate_input_files(workspace: &Path) -> Vec<String> {
    let Ok(Some(registry)) = dependency_sets::load(workspace) else {
        return Vec::new();
    };
    registry
        .sets
        .into_iter()
        .filter(|set| set.ecosystem == Ecosystem::Cargo)
        .flat_map(|set| set.manifests.into_iter().chain(set.locks))
        .collect()
}

fn affects_root_lock(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    let extension = Path::new(name).extension();
    file == BAZEL_LOCK
        || name.ends_with("MODULE.bazel")
        || extension.is_some_and(|ext| ext == "bzl" || ext == "patch")
        || under(file, "patches")
}

fn generate_scope(workspace: &Path, changed_files: &[String]) -> Vec<String> {
    let ignores = load_graph::read_bazelignore(workspace).unwrap_or_default();
    let lock_sets: Option<Vec<String>> = lock_hubs::resolver_sets(workspace)
        .ok()
        .map(|sets| sets.into_iter().map(|set| set.dir).collect());
    let crate_inputs = crate_input_files(workspace);
    let labels: Vec<String> = changed_files
        .iter()
        .filter(|file| file.as_str() != BAZEL_LOCK)
        .filter(|file| {
            lock_sets.as_ref().is_none_or(|dirs| {
                dirs.iter().any(|dir| under(file, dir))
                    || crate_inputs.contains(file)
                    || !gazelle_skips(workspace, &ignores, file)
            })
        })
        .map(|file| {
            let mut dir = Path::new(file).parent();
            while let Some(path) = dir {
                if workspace.join(path).is_dir() {
                    break;
                }
                dir = path.parent();
            }
            let dir_4 = dir.map(|path| path.to_string_lossy().replace('\\', "/"));
            format!("//{}:all", dir_4.unwrap_or_default())
        })
        .chain(
            changed_files
                .iter()
                .any(|file| affects_root_lock(file))
                .then(|| "//:all".to_owned()),
        )
        .collect();
    dx_plan::plan::generate_package_scope(&labels)
}

pub(crate) fn no_affected_targets(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> io::Result<()> {
    if output == OutputMode::Json {
        Ok(())
    } else if output == OutputMode::Diff {
        writeln!(err, "no affected targets")
    } else {
        writeln!(out, "no affected targets")
    }
}

fn started_with_plan(
    invocation: &Invocation,
    plan: &AffectedPlan,
) -> Result<Value, dx_output::OutputError> {
    command_started(invocation.command.name(), invocation.started_mode()).map(|mut started| {
        if let Some(map) = started.as_object_mut() {
            drop(map.insert("affected".to_owned(), plan.json(invocation.command)));
        }
        started
    })
}

fn finished_empty(
    invocation: &Invocation,
    plan: &AffectedPlan,
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let lint = invocation.command == Command::Check && !invocation.apply && !invocation.plan_only;
    let json = invocation.output == OutputMode::Json;
    if json {
        if let Err(exit) = emit_built(out, started_with_plan(invocation, plan)) {
            return exit;
        }
    } else if invocation.plan_only {
        if writeln!(err, "no affected targets").is_err() {
            return 1;
        }
    } else if no_affected_targets(invocation.output, out, err).is_err() {
        return 1;
    }
    let mut code = 0i32;
    if lint {
        match lint_commits(
            &plan.base,
            invocation.command,
            invocation.output,
            workspace,
            out,
            err,
        ) {
            Ok(true) => code = 1i32,
            Ok(false) => {}
            Err(exit) => return exit,
        }
    }
    if json && let Err(exit) = emit_event(out, &command_finished(code, &FinishedCounts::default()))
    {
        return exit;
    }
    code
}

fn report(
    failure: &PlanError,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    match failure {
        PlanError::Git(message) => refusal(output, out, err, message),
        PlanError::Resolve(error) => resolve_failed(output, out, err, error),
    }
}

fn resolve_plan(
    invocation: &Invocation,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    err: &mut dyn Write,
    text: bool,
) -> Result<AffectedPlan, PlanError> {
    let runs = query_runner.bazel_runs();
    let base = match invocation.since.as_deref() {
        Some(rev) => since_base(workspace, query_runner, rev),
        None => affected_base(workspace, query_runner, invocation.base.as_deref()),
    }?;
    if text {
        dx_output::write_stderr(err, format_args!("{}\n", resolving_line(&base)));
    }
    let mut plan = plan(
        invocation.command,
        workspace,
        query_runner,
        &invocation.bazel_startup_options,
        &registry::all_aspect_labels(),
        base,
        if invocation.lint_closure {
            LintScope::Dependents
        } else {
            LintScope::DirectUsers
        },
    )?;
    if !invocation.targets.is_empty() && !plan.empty() {
        let scope = resolve(
            &invocation.targets,
            workspace,
            query_runner,
            &invocation.bazel_startup_options,
        )?;
        narrow_to_scope(&mut plan, &scope.targets);
    }
    if plan.whole_repo
        && let Some(suite) = whole_repo_tests(workspace)?
    {
        use_fallback(&mut plan, invocation.command, suite);
    } else if invocation.command == Command::Check && !plan.empty() {
        split_tests(
            &mut plan,
            invocation,
            workspace,
            query_runner,
            &TagFilter::from_options(invocation.raw_bazel_options()),
        )?;
    }
    plan.queried_bazel = query_runner.bazel_runs() != runs;
    Ok(plan)
}

fn split_tests(
    plan: &mut AffectedPlan,
    invocation: &Invocation,
    workspace: &Path,
    runner: &dyn QueryRunner,
    filter: &TagFilter,
) -> Result<(), PlanError> {
    let whole_repo = plan.tests == ["//..."];
    if invocation.coverage && !plan.tests.is_empty() {
        let graph = match plan.graph.take() {
            Some(graph) => graph,
            None => RuleGraph::load(workspace, runner, &invocation.bazel_startup_options)?,
        };
        let candidates = if whole_repo {
            let excludes = exclude::load(workspace)?;
            let mut tests = graph.tests_of(&graph.own_sources(&plan.tests));
            tests.retain(|test| !exclude::covered(&excludes, test));
            tests
        } else {
            plan.tests.clone()
        };
        let (coverage, uncovered) = graph.coverage_split(&candidates);
        plan.coverage_tests = Some(if whole_repo {
            plan.tests.clone()
        } else {
            coverage
        });
        plan.tests = uncovered;
        plan.graph = Some(graph);
    }
    if let Some(graph) = plan.graph.as_ref() {
        if !graph.admits_any(&plan.tests, filter) {
            plan.tests.clear();
        }
        if let Some(coverage) = plan
            .coverage_tests
            .as_mut()
            .filter(|coverage| !graph.admits_any(coverage, filter))
        {
            coverage.clear();
        }
    }
    Ok(())
}

fn use_fallback(plan: &mut AffectedPlan, command: Command, suite: String) {
    if command == Command::Check {
        plan.tests = vec![suite.clone()];
        plan.coverage_tests = None;
    } else if tests_only(command) {
        plan.targets = vec![suite.clone()];
    }
    plan.fallback = Some(suite);
}

fn narrow_to_scope(plan: &mut AffectedPlan, scope: &[String]) {
    plan.targets = exclude::within(&plan.targets, scope);
    plan.whole_repo &= plan.targets == ["//..."];
    plan.tests = exclude::within(&plan.tests, scope);
    plan.format = exclude::within(&plan.format, scope);
    plan.lint = exclude::within(&plan.lint, scope);
    plan.typecheck = exclude::within(&plan.typecheck, scope);
    plan.generate = dx_plan::plan::generate_package_scope_within(&plan.generate, scope);
}

fn scope_handoff(next: &mut Invocation, plan: &AffectedPlan, workspace: &Path) {
    next.targets.clone_from(&plan.targets);
    next.affected_handoff = Some(AffectedHandoff {
        base: Some(plan.base.clone()),
        coverage_tests: plan.coverage_tests.clone().unwrap_or_default(),
        format: plan.format.clone(),
        generate: plan.generate.clone(),
        lint: plan.lint.clone(),
        tests: plan.tests.clone(),
        typecheck: plan.typecheck.clone(),
        whole_repo_tests: plan.fallback.is_some(),
        writable: Some(writable_paths(workspace, &plan.changed_files)),
    });
    if plan.whole_repo {
        next.discard_analysis_state();
    }
}

pub(crate) fn writable_paths(workspace: &Path, changed_files: &[String]) -> Vec<String> {
    let mut paths = changed_files.to_vec();
    for file in changed_files {
        if workspace.join(file).is_dir() {
            continue;
        }
        let mut dir = Path::new(file).parent();
        while let Some(path) = dir {
            let build = BUILD_FILE_NAMES
                .iter()
                .map(|name| path.join(name))
                .find(|candidate| workspace.join(candidate).is_file());
            if let Some(found) = build {
                paths.push(found.to_string_lossy().replace('\\', "/"));
                break;
            }
            dir = path.parent();
        }
    }
    paths.sort();
    paths.dedup();
    paths
}

fn list_plan(invocation: &Invocation, plan: &AffectedPlan, out: &mut dyn Write) -> i32 {
    if invocation.output == OutputMode::Json {
        if let Err(exit) = emit_built(out, started_with_plan(invocation, plan)) {
            return exit;
        }
        if let Err(exit) = emit_event(out, &command_finished(0, &FinishedCounts::default())) {
            return exit;
        }
        return 0;
    }
    let listing = plan.targets.iter().fold(String::new(), |mut text, label| {
        text.push_str(label);
        text.push('\n');
        text
    });
    match check_stdout_write(out.write_all(listing.as_bytes())) {
        Ok(()) => 0,
        Err(exit) => exit,
    }
}

pub(crate) fn execute_affected(invocation: &Invocation, env: Env<'_>) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        pid,
        nonce,
        out,
        err,
        ci,
        audit_today,
        actions,
        proc_root,
        edit_commit_json,
    } = env;
    let text = !invocation.quiet && matches!(invocation.output, OutputMode::Text { quiet: _quiet });
    let plan = match resolve_plan(invocation, workspace, query_runner, err, text) {
        Ok(plan) => plan,
        Err(failure) => return report(&failure, invocation.output, out, err),
    };
    if plan.empty() {
        return finished_empty(invocation, &plan, workspace, out, err);
    }
    if text {
        dx_output::write_stderr(err, format_args!("{}\n", plan.summary()));
        if let Some(warning) = plan.skipped_warning() {
            dx_output::write_stderr(err, format_args!("{warning}\n"));
        }
    }
    if invocation.plan_only {
        return list_plan(invocation, &plan, out);
    }
    let mut next = invocation.clone();
    next.affected = false;
    if invocation.command == Command::Deploy {
        let mut code = 0i32;
        for label in &plan.targets {
            next.targets = vec![label.clone()];
            let env_2 = Env {
                workspace,
                runner,
                query_runner,
                temp_dir,
                pid,
                nonce,
                out: &mut *out,
                err: &mut *err,
                ci,
                audit_today,
                actions,
                proc_root,
                edit_commit_json,
            };
            let step = execute(&next, env_2);
            if code == 0i32 {
                code = step;
            }
        }
        return code;
    }
    scope_handoff(&mut next, &plan, workspace);
    if invocation.command == Command::Build && plan.fallback.is_some() {
        next.analysis_only();
    }
    if invocation.output != OutputMode::Json {
        return execute(
            &next,
            Env {
                workspace,
                runner,
                query_runner,
                temp_dir,
                pid,
                nonce,
                out,
                err,
                ci,
                audit_today,
                actions,
                proc_root,
                edit_commit_json,
            },
        );
    }
    let mut injector = InjectAffected::new(out, plan.json(invocation.command));
    let code = execute(
        &next,
        Env {
            workspace,
            runner,
            query_runner,
            temp_dir,
            pid,
            nonce,
            out: &mut injector,
            err,
            ci,
            audit_today,
            actions,
            proc_root,
            edit_commit_json,
        },
    );
    exit_after_finish(code, injector.finish())
}

fn exit_after_finish(code: i32, finished: io::Result<()>) -> i32 {
    if code != 0i32 {
        return code;
    }
    match check_stdout_write(finished) {
        Ok(()) => 0,
        Err(exit) => exit,
    }
}
