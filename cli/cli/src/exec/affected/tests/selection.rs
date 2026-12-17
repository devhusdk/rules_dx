use super::*;

#[test]
fn root_package_labels_are_audited_only_when_a_root_scoped_set_exists() {
    let lock = Ecosystem::Npm.lockfiles()[0].as_str();
    let set = |package: &str| {
        format!(
            "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//{package}:{lock}\")\n"
        )
    };
    let root = dx_test_scratch::tempdir("dx-affected-root-scope-");
    write(root.path(), "MODULE.bazel", &set("")).unwrap();
    assert!(audit_owned(root.path(), "//:node_modules"));
    assert!(!audit_owned(root.path(), "//foo:bar"));
    let other = dx_test_scratch::tempdir("dx-affected-other-scope-");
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

#[test]
fn generate_scope_visits_only_the_root_for_the_bazel_lock() {
    let dir = dx_test_scratch::tempdir("dx-affected-generate-lock-");
    write(dir.path(), "svc/a.py", "x = 1\n").unwrap();
    let files =
        |names: &[&str]| -> Vec<String> { names.iter().map(|name| (*name).to_owned()).collect() };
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
    let dir = dx_test_scratch::tempdir("dx-affected-generate-root-lock-");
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
    let dir = dx_test_scratch::tempdir("dx-affected-generate-excluded-");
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
    let dir = dx_test_scratch::tempdir("dx-affected-generate-lock-set-");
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
    let dir = dx_test_scratch::tempdir("dx-affected-generate-crate-");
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
    drop(dx_test_git::git_ok(
        root,
        root,
        &["checkout", "--quiet", "main"],
    ));
    write(root, "BUILD.bazel", "# gazelle:exclude a\n").unwrap();
    dx_test_git::commit_all(root, root, "exclude");
    drop(dx_test_git::git_ok(
        root,
        root,
        &["checkout", "--quiet", "-B", "topic"],
    ));
    write(root, "a/a.txt", "changed\n").unwrap();
    let (plan, _) = run(root, Command::Check, &[&graph()]);
    assert!(!plan.targets.is_empty(), "expected non-empty");
    assert!(plan.generate.is_empty(), "{:?}", plan.generate);
}

#[test]
fn generate_scope_uses_the_nearest_existing_directory() {
    let dir = dx_test_scratch::tempdir("dx-affected-generate-scope-");
    write(dir.path(), "svc/new.py", "x = 1\n").unwrap();
    write(dir.path(), "lib/a/b.py", "x = 1\n").unwrap();
    let files =
        |names: &[&str]| -> Vec<String> { names.iter().map(|name| (*name).to_owned()).collect() };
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
    let dir = dx_test_scratch::tempdir("dx-affected-writable-");
    write(dir.path(), "BUILD.bazel", "").unwrap();
    write(dir.path(), "svc/BUILD", "").unwrap();
    write(dir.path(), "svc/src/a.rs", "").unwrap();
    write(dir.path(), "svc/sub/BUILD.bazel", "").unwrap();
    write(dir.path(), "lib/b.py", "").unwrap();
    let files =
        |names: &[&str]| -> Vec<String> { names.iter().map(|name| (*name).to_owned()).collect() };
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
                (None, Path::new("/nonexistent")),
                &mut out,
                &mut Vec::new()
            ),
            0i32,
            "{words:?}"
        );
        let text = String::from_utf8(out).expect("utf8");
        let first: Value = serde_json::from_str(text.lines().next().expect("line")).expect("json");
        assert_eq!(first["mode"], expected, "{words:?}");
        assert!(first["affected"].is_object(), "{words:?}");
        if words[0] == "check" {
            assert_eq!(first["affected"]["tests"], json!([]), "{words:?}");
        } else if words[0] == "test" {
            assert!(first["affected"].get("tests").is_none(), "{words:?}");
        }
    }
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
    drop(dx_test_git::git_ok(
        root,
        root,
        &["commit", "--quiet", "-am", "topic"],
    ));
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
fn the_first_run_runs_everything_and_a_green_run_becomes_the_baseline() {
    let dir = repo();
    let root = dir.path();
    let invocation = args::parse(&cli::strings(&["build", "--affected"])).expect("parses");
    let graph = graph();
    let runner = GitRunner::new(&[&graph, &graph]);
    let (first, pending) =
        resolve_plan(&invocation, root, &runner, &mut Vec::new(), false).expect("first");
    assert!(first.whole_repo);
    assert_eq!(first.base, "none");
    assert_eq!(first.widened[0].reason, "no baseline from an earlier run");
    let mut err = Vec::new();
    save_baseline(1i32, None, &RunRecord::default(), &mut err);
    save_baseline(0i32, pending, &RunRecord::default(), &mut err);
    assert_eq!(String::from_utf8_lossy(&err), "");
    write(root, "a/b.txt", "second\n").unwrap();
    let (second, _) =
        resolve_plan(&invocation, root, &runner, &mut Vec::new(), false).expect("second");
    assert_eq!(second.changed_files, ["a/b.txt"]);
    assert_eq!(second.base.len(), 12);
    assert_eq!(second.targets, ["//a:lib", "//a:t"]);
}

#[test]
fn a_run_without_changes_leaves_the_saved_baseline_untouched() {
    let dir = repo();
    let root = dir.path();
    let invocation = args::parse(&cli::strings(&["build", "--affected"])).expect("parses");
    let graph = graph();
    let runner = GitRunner::new(&[&graph, &graph]);
    let saved = dx_path::state::affected_baseline_dir(root).join(baseline_key_of(&invocation));
    let modified = || {
        fs::metadata(&saved)
            .expect("saved")
            .modified()
            .expect("mtime")
    };
    let run = || {
        let (plan, pending) =
            resolve_plan(&invocation, root, &runner, &mut Vec::new(), false).expect("plan");
        let mut err = Vec::new();
        save_baseline(0i32, pending, &RunRecord::default(), &mut err);
        assert_eq!(String::from_utf8_lossy(&err), "");
        plan
    };
    assert!(run().whole_repo);
    let old = std::time::UNIX_EPOCH + core::time::Duration::from_hours(24);
    fs::File::options()
        .write(true)
        .open(&saved)
        .and_then(|file| file.set_modified(old))
        .expect("backdates the baseline");
    let unchanged = run();
    assert!(unchanged.empty());
    assert_eq!(modified(), old);
    write(root, "a/b.txt", "second\n").unwrap();
    let changed = run();
    assert_eq!(changed.changed_files, ["a/b.txt"]);
    assert_ne!(modified(), old);
}

#[test]
fn a_green_coverage_check_is_also_the_baseline_of_the_plain_check() {
    let dir = repo();
    let root = dir.path();
    let coverage =
        args::parse(&cli::strings(&["check", "--coverage", "--affected"])).expect("parses");
    let plain = args::parse(&cli::strings(&["check", "--affected"])).expect("parses");
    let graph = graph();
    let runner = GitRunner::new(&[&graph, &graph, &graph, &graph]);
    let (_, pending) =
        resolve_plan(&coverage, root, &runner, &mut Vec::new(), false).expect("coverage");
    let mut err = Vec::new();
    save_baseline(0i32, pending, &RunRecord::default(), &mut err);
    assert_eq!(String::from_utf8_lossy(&err), "");
    write(root, "a/b.txt", "second\n").unwrap();
    for invocation in [&plain, &coverage] {
        let (next, _) =
            resolve_plan(invocation, root, &runner, &mut Vec::new(), false).expect("next");
        assert_eq!(next.changed_files, ["a/b.txt"]);
        assert_eq!(next.base.len(), 12);
    }
}

#[test]
fn a_green_plain_check_is_not_the_baseline_of_the_coverage_check() {
    let dir = repo();
    let root = dir.path();
    let coverage =
        args::parse(&cli::strings(&["check", "--coverage", "--affected"])).expect("parses");
    let plain = args::parse(&cli::strings(&["check", "--affected"])).expect("parses");
    let graph = graph();
    let runner = GitRunner::new(&[&graph, &graph, &graph, &graph]);
    let (_, pending) = resolve_plan(&plain, root, &runner, &mut Vec::new(), false).expect("plain");
    save_baseline(0i32, pending, &RunRecord::default(), &mut Vec::new());
    let (next, _) =
        resolve_plan(&coverage, root, &runner, &mut Vec::new(), false).expect("coverage");
    assert_eq!(next.base, "none");
}

#[test]
fn the_universe_query_never_names_rdeps_or_external_repos() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = graph();
    let (_, runner) = run(dir.path(), Command::Build, &[&graph]);
    for expression in runner.expressions.borrow().iter() {
        assert_eq!(expression, "kind('rule', deps(//...))");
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
fn why_chains_run_from_the_changed_file_to_each_selected_target() {
    let dir = repo();
    write(dir.path(), "a/a.txt", "changed\n").unwrap();
    let graph = graph();
    let (plan, _) = run(dir.path(), Command::Build, &[&graph]);
    assert_eq!(plan.targets, ["//a:lib", "//a:t"]);
    let by_target = |name: &str| plan.why.iter().find(|why| why.target == name).expect(name);
    let lib = by_target("//a:lib");
    assert_eq!(lib.chain, ["//a:a.txt", "//a:lib"]);
    assert_eq!(lib.cause, Some(Cause::Path("a/a.txt".to_owned())));
    assert_eq!(lib.reason, "changed file a/a.txt");
    let test = by_target("//a:t");
    assert_eq!(test.chain, ["//a:a.txt", "//a:lib", "//a:t"]);
    assert_eq!(
        test.line(),
        "dx: affected: //a:t: a/a.txt -> //a:lib -> //a:t (changed file a/a.txt)"
    );
    assert_eq!(
        plan.json(Command::Build)["why"][1],
        json!({
            "target": "//a:t",
            "reason": "changed file a/a.txt",
            "chain": ["//a:a.txt", "//a:lib", "//a:t"],
            "from": {"path": "a/a.txt"},
        })
    );
}

#[test]
fn why_for_a_whole_repo_run_names_each_reason_once() {
    let dir = repo();
    write(dir.path(), ".bazelrc", "build --foo\n").unwrap();
    let graph = graph();
    let (plan, _) = run(dir.path(), Command::Build, &[&graph]);
    assert!(plan.whole_repo);
    assert_eq!(plan.why.len(), plan.widened.len());
    assert_eq!(plan.why[0].target, "//...");
    assert_eq!(plan.why[0].cause, Some(Cause::Scope("//...".to_owned())));
    assert_eq!(
        plan.why[0].line(),
        format!("dx: affected: //... ({})", plan.why[0].reason)
    );
}

#[test]
fn long_why_chains_keep_the_first_two_and_last_two_steps() {
    let why = Why {
        cause: Some(Cause::Repo("@@dep".to_owned())),
        chain: (0..9).map(|n| format!("//p:n{n}")).collect(),
        reason: "changed external repo dep".to_owned(),
        target: "//p:n8".to_owned(),
    };
    assert_eq!(
        why.line(),
        "dx: affected: //p:n8: @@dep -> //p:n0 -> //p:n1 -> ... -> //p:n7 -> //p:n8 (changed external repo dep)"
    );
}

#[test]
fn renames_count_both_paths_and_keep_owners() {
    let dir = repo();
    let root = dir.path();
    drop(dx_test_git::git_ok(
        root,
        root,
        &["mv", "a/a.txt", "a/c.txt"],
    ));
    let graph = graph();
    let (plan, _) = run(root, Command::Lint, &[&graph]);
    assert_eq!(plan.changed_files, ["a/a.txt", "a/c.txt"]);
    assert!(plan.widened.is_empty(), "{:?}", plan.widened);
    assert_eq!(plan.targets, ["//a:lib", "//a:t"]);
}

#[test]
fn workspace_inputs_widen_to_everything_with_a_reason() {
    let dir = repo();
    write(dir.path(), ".bazelversion", "9.0.0\n").unwrap();
    let (plan, _) = run(dir.path(), Command::Test, &[&graph()]);
    assert_eq!(plan.targets, ["//a:t"]);
    assert_eq!(plan.widened[0].scope, "//...");
    assert_eq!(plan.widened[0].reason, "workspace input .bazelversion");
    assert!(plan.summary().contains("widened to //..."));
}

fn uncached_graph() -> String {
    let test = |name: &str, tags: &[&str]| {
        json!({"name": name, "ruleClass": "sh_test", "ruleInput": ["//a:a.txt"],
            "attribute": [{"name": "tags", "stringListValue": tags}]})
    };
    rules_graph(&[
        test("//a:plain", &[]),
        test("//a:external", &["external"]),
        test("//a:uncached", &["no-cache"]),
        test("//a:no_remote_cache", &["no-remote-cache"]),
        test("//a:manual_external", &["external", "manual"]),
        test("//a:a", &["external", "manual"]),
        json!({"name": "//a:suite", "ruleClass": "test_suite",
            "ruleInput": ["//a:manual_external"]}),
    ])
}

fn rerun_on_a_clean_tree(words: &[&str]) -> AffectedPlan {
    let graph = uncached_graph();
    let dir = repo();
    let root = dir.path();
    let invocation = args::parse(&cli::strings(words)).expect("parses");
    let runner = GitRunner::new(&[&graph, &graph, &graph, &graph]);
    let (_, pending) =
        resolve_plan(&invocation, root, &runner, &mut Vec::new(), false).expect("first");
    save_baseline(0i32, pending, &RunRecord::default(), &mut Vec::new());
    let (next, _) = resolve_plan(&invocation, root, &runner, &mut Vec::new(), false).expect("next");
    assert!(next.changed_files.is_empty(), "{words:?}");
    next
}

#[test]
fn tests_bazel_never_caches_run_again_on_a_clean_tree() {
    let uncached: &[&str] = &["//a:external", "//a:uncached"];
    for (words, targets, tests) in [
        (&["test", "--affected"][..], uncached, &[][..]),
        (&["coverage", "--affected"][..], uncached, &[][..]),
        (&["check", "--affected"][..], uncached, uncached),
        (
            &["test", "--affected", "//a:manual_external"][..],
            &["//a:manual_external"][..],
            &[][..],
        ),
        (&["test", "--affected", "//a"][..], &["//a:a"][..], &[][..]),
        (
            &["test", "--affected", "//a:suite"][..],
            &["//a:manual_external"][..],
            &[][..],
        ),
        (&["test", "--affected", "//a:all"][..], uncached, &[][..]),
        (&["test", "--affected", "//a:plain"][..], &[][..], &[][..]),
    ] {
        let next = rerun_on_a_clean_tree(words);
        assert_eq!(next.targets, targets, "{words:?}");
        assert_eq!(next.tests, tests, "{words:?}");
    }
}

#[test]
fn options_that_make_bazel_rerun_every_test_select_every_test() {
    let every: &[&str] = &[
        "//a:external",
        "//a:no_remote_cache",
        "//a:plain",
        "//a:uncached",
    ];
    let uncached: &[&str] = &["//a:external", "//a:uncached"];
    for (options, check, selected) in [
        (&["--runs_per_test=2"][..], false, every),
        (&["--runs_per_test=2"][..], true, every),
        (&["--runs_per_test=//a:.*@3"][..], false, every),
        (
            &["--runs_per_test=3", "--runs_per_test=1"][..],
            false,
            uncached,
        ),
        (&["--runs_per_test=1"][..], false, uncached),
        (
            &["--runs_per_test=//b:.*@2", "--runs_per_test=1"][..],
            false,
            uncached,
        ),
        (&["--nocache_test_results"][..], false, every),
        (&["--cache_test_results=no"][..], false, every),
        (
            &["--cache_test_results=no", "--cache_test_results=auto"][..],
            false,
            uncached,
        ),
        (&["-t-"][..], false, every),
        (
            &["--runs_per_test=2", "--cache_test_results=yes"][..],
            false,
            uncached,
        ),
    ] {
        let mut words = vec![if check { "check" } else { "test" }, "--affected", "--"];
        words.extend(options);
        let next = rerun_on_a_clean_tree(&words);
        assert_eq!(next.targets, selected, "{words:?}");
        let tests: &[&str] = if check { selected } else { &[] };
        assert_eq!(next.tests, tests, "{words:?}");
    }
}

#[test]
fn a_build_does_not_rerun_tests_bazel_never_caches() {
    let dir = repo();
    let root = dir.path();
    let invocation = args::parse(&cli::strings(&["build", "--affected"])).expect("parses");
    let graph = uncached_graph();
    let runner = GitRunner::new(&[&graph, &graph]);
    let (_, pending) =
        resolve_plan(&invocation, root, &runner, &mut Vec::new(), false).expect("first");
    save_baseline(0i32, pending, &RunRecord::default(), &mut Vec::new());
    let (next, _) = resolve_plan(&invocation, root, &runner, &mut Vec::new(), false).expect("next");
    assert!(next.empty());
}

#[test]
fn a_changed_env_inherit_value_reruns_the_tests_that_inherit_it() {
    let dir = repo();
    let graph = rules_graph(&[
        json!({"name": "//a:token_test", "ruleClass": "sh_test", "ruleInput": ["//a:a.txt"],
            "attribute": [{"name": "env_inherit", "stringListValue": ["TOKEN"]}]}),
        json!({"name": "//a:region_test", "ruleClass": "sh_test", "ruleInput": ["//a:a.txt"],
            "attribute": [{"name": "env_inherit", "selectorList": {"elements": [{"entries": [
                {"label": "//conditions:default", "stringListValue": ["REGION"]}]}]}}]}),
        json!({"name": "//a:plain_test", "ruleClass": "sh_test", "ruleInput": ["//a:a.txt"]}),
        json!({"name": "//a:manual_token_test", "ruleClass": "sh_test", "ruleInput": ["//a:a.txt"],
            "attribute": [{"name": "env_inherit", "stringListValue": ["TOKEN"]},
                {"name": "tags", "stringListValue": ["manual"]}]}),
        json!({"name": "//a:starlark_test", "ruleClass": "x_test", "ruleInput": ["//a:a.txt"],
            "ruleClassKey": "//a:defs.bzl%x_test"}),
    ]);
    let runner = GitRunner::new(&[&graph]);
    let rules = RuleGraph::load(dir.path(), &runner, &[])
        .expect("graph")
        .rule_digests();
    let env = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    };
    let before = rules.with_env(&env(&[("TOKEN", "one"), ("OTHER", "x")]));
    for (name, now, rerun) in [
        (
            "nothing changed",
            env(&[("TOKEN", "one"), ("OTHER", "x")]),
            &[][..],
        ),
        (
            "a new token",
            env(&[("TOKEN", "two"), ("OTHER", "x")]),
            &[
                "//a:manual_token_test",
                "//a:starlark_test",
                "//a:token_test",
            ][..],
        ),
        (
            "an unset token",
            env(&[("OTHER", "x")]),
            &[
                "//a:manual_token_test",
                "//a:starlark_test",
                "//a:token_test",
            ][..],
        ),
        (
            "an empty token",
            env(&[("TOKEN", ""), ("OTHER", "x")]),
            &[
                "//a:manual_token_test",
                "//a:starlark_test",
                "//a:token_test",
            ][..],
        ),
        (
            "a region appears",
            env(&[("TOKEN", "one"), ("OTHER", "x"), ("REGION", "eu")]),
            &["//a:region_test", "//a:starlark_test"][..],
        ),
        (
            "a variable no env_inherit names changes",
            env(&[("TOKEN", "one"), ("OTHER", "y")]),
            &["//a:starlark_test"][..],
        ),
    ] {
        let reruns: Vec<String> = before.reruns(&now).into_keys().collect();
        assert_eq!(reruns, rerun, "{name}");
    }
}

fn rc_policy(rc: &str) -> BazelRcPolicy {
    let mut policy = dx_process::rc::current().clone();
    policy.rc_lines = dx_process::rc::sections::load_rc(
        &|_| None,
        Path::new("/ws"),
        &|path| (path == Path::new("/ws/.bazelrc")).then(|| rc.to_owned()),
        false,
        &[],
    );
    policy
}

fn invocation_of(command: &str, options: &[&str]) -> Invocation {
    let mut words = vec![command, "--affected", "--"];
    words.extend(options);
    args::parse(&cli::strings(&words)).expect("parses")
}

#[test]
fn rc_sections_and_configs_the_tests_read_decide_whether_every_test_reruns() {
    for (rc, command, options, every) in [
        ("test --runs_per_test=2\n", "test", &[][..], true),
        ("test --runs_per_test=2\n", "check", &[][..], true),
        ("coverage --runs_per_test=2\n", "test", &[][..], false),
        ("test:ci --runs_per_test=2\n", "test", &[][..], false),
        (
            "test:ci --runs_per_test=2\n",
            "test",
            &["--config=ci"][..],
            true,
        ),
        (
            "test:ci --runs_per_test=2\n",
            "check",
            &["--config=ci"][..],
            true,
        ),
        (
            "test:ci --cache_test_results=n\n",
            "check",
            &["--config=ci"][..],
            true,
        ),
    ] {
        let reason = every_test_reason(&invocation_of(command, options), &rc_policy(rc));
        assert_eq!(reason.is_some(), every, "{rc} {command} {options:?}");
    }
}

#[test]
fn a_check_keys_the_env_its_tests_inherit_from_the_test_rc_section() {
    let rc = "test --test_env=TOKEN\ntest:ci --action_env=REGION\n";
    let policy = rc_policy(rc);
    let key = |command: &str, options: &[&str], value: &str| {
        let value = value.to_owned();
        baseline_key_with(
            &invocation_of(command, options),
            &policy,
            &move |name: &str| matches!(name, "TOKEN" | "REGION").then(|| value.clone()),
        )
    };
    for (command, options, keyed) in [
        ("check", &[][..], true),
        ("check", &["--config=ci"][..], true),
        ("test", &["--config=ci"][..], true),
        ("build", &[][..], false),
    ] {
        assert_eq!(
            key(command, options, "one") != key(command, options, "two"),
            keyed,
            "{command} {options:?}"
        );
    }
}

#[test]
fn inherited_env_values_and_the_bazel_version_are_part_of_the_local_key() {
    let policy = dx_process::rc::current();
    let key = |options: &[&str], get: &dyn Fn(&str) -> Option<String>| {
        let mut words = vec!["test", "--affected", "--"];
        words.extend(options);
        let invocation = args::parse(&cli::strings(&words)).expect("parses");
        baseline_key_with(&invocation, policy, get)
    };
    let one = |name: &str| (name == "TOKEN").then(|| "one".to_owned());
    let two = |name: &str| (name == "TOKEN").then(|| "two".to_owned());
    let unset = |_: &str| None;
    for (options, changes) in [
        (&["--action_env=TOKEN"][..], true),
        (&["--test_env=TOKEN"][..], true),
        (&["--repo_env=TOKEN"][..], true),
        (&["--action_env=TOKEN=fixed"][..], false),
    ] {
        assert_eq!(
            key(options, &one) != key(options, &two),
            changes,
            "{options:?}"
        );
    }
    let version = |name: &str| (name == "USE_BAZEL_VERSION").then(|| "9.4.0".to_owned());
    assert_ne!(key(&[], &unset), key(&[], &version));
}
