use super::lock_resolvers::composer_set;
use super::*;

#[test]
fn generate_runs_repo_wide_and_preserves_bazel_status() {
    let harness = Harness::generate_witness("xyz\n", "generate-text");
    let (code, out, err) = harness.run(&["generate", "--apply", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(out.contains("Running generate for //..."), "{out}");
    assert!(
        out.contains("Modified rust/tests/fixtures/hello/BUILD.bazel"),
        "{out}"
    );
    assert_eq!(err, "", "{err}");
    assert!(
        harness.query.calls.borrow().is_empty(),
        "repo-wide generate issues no ownership queries"
    );

    let mut failing = Harness::generate_witness("xyz\n", "generate-fails");
    failing.bazel_code = 2i32;
    let (code_9, _, _) = failing.run(&["generate", "--apply", "--output=text"]);
    assert_eq!(code_9, 2i32);
}

#[test]
fn generate_json_reports_changes_mutations_and_notices() {
    let mut harness = Harness::new("generate-json");
    harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", "xyz\n");
    harness.intended = Some(intended_witness(
        "default",
        true,
        &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
        &intended_ignored("rust/tests/fixtures/hello/BUILD.bazel", "rust", "serde"),
    ));
    let (code, out, err) = harness.run(&["generate", "--apply", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("\"command_started\""), "{out}");
    assert!(out.contains("\"mode\":\"default\""), "{out}");
    assert!(out.contains("\"event\":\"change\""), "{out}");
    assert!(!out.contains("\"event\":\"mutation\""), "{out}");
    assert!(out.contains("\"effect\":\"applied\""), "{out}");
    assert!(!out.contains("\"edits\""), "{out}");
    assert!(out.contains("\"code\":\"ignored_import\""), "{out}");
    assert!(out.contains("\"results_complete\":true"), "{out}");
    assert!(
        out.contains("\"changes\":{\"applied\":1,\"create\":0,\"modify\":1,\"refused\":0}"),
        "{out}"
    );
    assert!(out.contains("\"exit_code\":0"), "{out}");
}

fn lock_workspace(name: &str, mode: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source(Ecosystem::Npm.lockfile(), "");
    harness.write_source(
        manifest_of(Ecosystem::Npm),
        "{\"dependencies\":{\"left-pad\":\"1.3.0\"}}",
    );
    harness.intended = Some(intended_witness(mode, true, "", ""));
    harness
}

#[test]
fn generate_apply_wires_the_root_lock_files() {
    let harness = lock_workspace("generate-lock-apply", "default");
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let module = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
    assert!(
        module.contains(&format!("pnpm_lock = \"//:{}\"", Ecosystem::Npm.lockfile())),
        "{module}"
    );
    let settings =
        fs::read_to_string(harness.workspace.join("pnpm-workspace.yaml")).expect("pnpm settings");
    assert_eq!(settings, dx_adopt::PNPM_SETTINGS);
    assert!(err.contains("wrote pnpm-workspace.yaml"), "{err}");
}

#[test]
fn generate_check_only_reports_the_lock_stanzas() {
    let harness = lock_workspace("generate-lock-check", "check");
    let (code, out, err) = harness.run(&["generate"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("run dx generate --apply"), "{err}");
    let module = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
    assert_eq!(module, "module(name = \"app\")\n");
}

fn module_lock_workspace(name: &str, mode: &str, recorded: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    harness.write_source("MODULE.bazel.lock", "kept\n");
    harness.intended = Some(intended_witness(mode, true, "", ""));
    harness.recorded_lock = Some(recorded.as_bytes().to_vec());
    harness
}

fn write_settled(harness: &Harness, path: &str, text: &str) {
    dx_test_scratch::write_settled(&harness.workspace, path, text).expect("write");
}

#[test]
fn a_clean_check_is_not_rerun_until_an_input_changes() {
    let harness = module_lock_workspace("generate-clean-stamp", "check", "kept\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    write_settled(&harness, "pkg/defs.bzl", "");
    write_settled(&harness, "pkg/a.py", "x = 1\n");
    let launches = || harness.build_argv.borrow().len();
    let run = |label: &str| {
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 0i32, "{label}: {out}{err}");
    };
    run("first");
    let first = launches();
    assert!(first > 0, "the first check runs generate");
    run("second");
    assert_eq!(launches(), first, "an unchanged workspace launches nothing");
    for (path, text) in [
        ("pkg/BUILD.bazel", "# edit\n"),
        ("pkg/defs.bzl", "# edit\n"),
        ("pkg/a.py", "x = 22\n"),
        ("MODULE.bazel", "module(name = \"app\", version = \"1\")\n"),
        (".bazelrc", "build --jobs=2\n"),
        (".bazelversion", "9.4.0\n"),
    ] {
        let before = launches();
        write_settled(&harness, path, text);
        run(path);
        assert!(launches() > before, "{path} reruns generate");
        let settled = launches();
        run(path);
        assert_eq!(
            launches(),
            settled,
            "{path}: the next check is skipped again"
        );
    }
    let outside = dx_test_scratch::tempdir("dx-generate-outside-rc-");
    let rc = outside.path().join("extra.rc");
    dx_test_scratch::write_settled(outside.path(), "extra.rc", "build --jobs=1\n").expect("rc");
    write_settled(&harness, ".bazelrc", &format!("import {}\n", rc.display()));
    run("import");
    let imported = launches();
    dx_test_scratch::write_settled(outside.path(), "extra.rc", "build --jobs=2\n").expect("rc");
    run("outside rc");
    assert!(
        launches() > imported,
        "an rc file outside the workspace reruns generate"
    );
}

#[test]
fn a_piped_check_with_a_remembered_set_replays_the_clean_check_of_a_terminal() {
    let harness = module_lock_workspace("generate-clean-piped", "check", "kept\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    let launches = || harness.build_argv.borrow().len();
    let (code, out, err) = harness.run(&["generate"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let first = launches();
    let mut piped = harness.parse_words(&["generate"], false).expect("parse");
    piped.piped = true;
    piped.bazel_options.insert(
        0,
        format!("--repo_env={}=rust", dx_plan::plan::QUALITY_SET_ENV),
    );
    let runner = harness.runner();
    let (mut piped_out, mut piped_err) = (Vec::new(), Vec::new());
    let piped_code = harness.run_streams(&piped, &runner, &mut piped_out, &mut piped_err);
    assert_eq!(piped_code, 0i32, "{}", String::from_utf8_lossy(&piped_err));
    assert_eq!(launches(), first, "a piped check launches nothing");
}

#[test]
fn a_clean_scoped_apply_is_not_rerun_until_an_input_changes() {
    let mut harness = Harness::new("generate-clean-apply-stamp");
    harness.write_source("BUILD.bazel", "");
    harness.intended = Some(intended_witness("check", true, "", ""));
    write_settled(&harness, "pkg/BUILD.bazel", "");
    write_settled(&harness, "pkg/a.py", "x = 1\n");
    let generates = || harness.build_argv.borrow().len();
    let run = || {
        let (_, out, err) = harness.run(&["check", "--apply", "pkg/a.py"]);
        assert!(
            out.contains("Running generate") || err.contains("phase generate"),
            "{out}{err}"
        );
    };
    run();
    let first = generates();
    assert!(first > 0, "the first apply runs generate");
    run();
    assert_eq!(generates(), first, "an unchanged workspace skips generate");
    write_settled(&harness, "pkg/a.py", "x = 22\n");
    run();
    assert!(generates() > first, "an edited input reruns generate");
}

#[test]
fn a_clean_check_skips_the_wiring_and_probes_no_resolver() {
    let (mut harness, hub) = composer_set("generate-clean-notes");
    write_settled(&harness, &format!("php/{}", hub.manifest), "{}");
    harness.intended = Some(intended_witness("check", true, "", ""));
    let mut launches = Vec::new();
    for label in ["first", "second"] {
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 0i32, "{label}: {out}{err}");
        assert!(!err.contains("lock of web"), "{label}: {err}");
        launches.push(harness.build_argv.borrow().len());
    }
    assert_eq!(launches[1], launches[0], "the second check is a clean hit");
    let calls = harness.query.calls.borrow();
    assert!(calls.is_empty(), "a check probes no resolver: {calls:?}");
}
#[test]
fn a_clean_record_keeps_the_notes_around_the_lock_checks() {
    let mut wiring = Wiring::default();
    let mut err = Vec::new();
    for note in ["before", "lock", "after"] {
        wiring.info(&mut err, note.to_owned());
    }
    let mut owned = NoticeEvent::info("ancestor_owned", "listed by //pkg:all");
    owned.path = Some("pkg/sub".to_owned());
    owned.labels = Some(vec!["//pkg:all".to_owned()]);
    let body = clean_body(&wiring, 1..2, core::slice::from_ref(&owned));
    let recorded = recorded_run(&body).expect("a clean record");
    assert_eq!(recorded.before, ["before"]);
    assert_eq!(recorded.after, ["after"]);
    let notices: Vec<NoticeEvent> = recorded
        .notices
        .into_iter()
        .map(NoticeEvent::from)
        .collect();
    assert_eq!(notices, [owned]);
    assert_eq!(
        recorded_run(b"clean\n[[\"before\"],[\"after\"]]"),
        None,
        "an older record"
    );
}

#[test]
fn a_clean_check_with_notices_is_not_rerun_and_replays_them() {
    let mut harness = Harness::new("generate-clean-notices");
    harness.write_source("BUILD.bazel", "");
    harness.intended = Some(intended_witness(
        "check",
        true,
        "",
        &intended_ignored("pkg", "python", "rpds"),
    ));
    write_settled(&harness, "pkg/BUILD.bazel", "");
    write_settled(&harness, "pkg/a.py", "import rpds\n");
    let launches = || harness.build_argv.borrow().len();
    let notices = |out: &str| -> Vec<serde_json::Value> {
        out.lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|event| event["event"] == "notice")
            .collect()
    };
    let (code, first_out, err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code, 0i32, "{first_out}{err}");
    let first = launches();
    assert!(first > 0, "the first check runs generate");
    let first_notices = notices(&first_out);
    assert_eq!(first_notices.len(), 1, "{first_out}");
    let (second_code, second_out, second_err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(second_code, 0i32, "{second_out}{second_err}");
    assert_eq!(launches(), first, "an unchanged workspace launches nothing");
    assert_eq!(
        notices(&second_out),
        first_notices,
        "the notices are replayed"
    );
    write_settled(&harness, "pkg/a.py", "import rpds\nx = 1\n");
    let (third_code, _, third_err) = harness.run(&["generate", "--output=json"]);
    assert_eq!(third_code, 0i32, "{third_err}");
    assert!(launches() > first, "an edited source reruns generate");
}

fn module_launches(harness: &Harness) -> usize {
    harness
        .build_argv
        .borrow()
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == "mod"))
        .count()
}

#[test]
fn a_rust_comment_edit_skips_generate_and_other_edits_skip_only_the_module_check() {
    let harness = module_lock_workspace("generate-fact-stamp", "check", "kept\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    write_settled(&harness, "pkg/lib.rs", "use serde::Serialize;\nfn f() {}\n");
    let run = |label: &str| {
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 0i32, "{label}: {out}{err}");
        (harness.build_argv.borrow().len(), module_launches(&harness))
    };
    let (first, first_mods) = run("first");
    assert!(first_mods > 0, "the first check reads the module graph");

    write_settled(
        &harness,
        "pkg/lib.rs",
        "// note\nuse serde::Serialize;\nfn f() {} /* x */\n",
    );
    assert_eq!(
        run("comment"),
        (first, first_mods),
        "a comment edit launches nothing"
    );
    assert_eq!(run("comment again"), (first, first_mods));

    for (path, text) in [
        ("pkg/lib.rs", "use serde::Deserialize;\nfn f() {}\n"),
        ("pkg/new.rs", "fn g() {}\n"),
        ("pkg/a.py", "x = 1\n"),
    ] {
        let (before, before_mods) = run("before");
        write_settled(&harness, path, text);
        let (after, after_mods) = run(path);
        assert!(after > before, "{path} reruns generate");
        assert_eq!(after_mods, before_mods, "{path} keeps the module check");
    }

    for (path, text) in [
        ("MODULE.bazel", "module(name = \"app\", version = \"1\")\n"),
        (".bazelrc", "common --registry=file:///r\n"),
        (".bazelversion", "9.4.0\n"),
        ("pkg/Cargo.toml", "[package]\n"),
    ] {
        let (_, before_mods) = run("before");
        write_settled(&harness, path, text);
        let (_, after_mods) = run(path);
        assert!(after_mods > before_mods, "{path} reruns the module check");
    }
}

fn module_launches_of(harness: &Harness, verb: &str) -> usize {
    harness
        .build_argv
        .borrow()
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == "mod") && argv.iter().any(|arg| arg == verb))
        .count()
}

#[test]
fn a_clean_tidy_check_is_not_rerun_until_a_module_input_changes() {
    let harness = module_lock_workspace("generate-tidy-stamp", "check", "kept\n");
    let run = |label: &str| {
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 0i32, "{label}: {out}{err}");
        (
            module_launches_of(&harness, "deps"),
            module_launches_of(&harness, "tidy"),
        )
    };
    assert_eq!(
        run("first"),
        (0, 1),
        "a clean tidy also proves the lock current"
    );
    write_settled(&harness, "notes.md", "# notes\n");
    assert_eq!(run("root data edit"), (0, 1), "the check does not rerun");
    write_settled(
        &harness,
        "MODULE.bazel",
        "module(name = \"app\", version = \"1\")\n",
    );
    assert_eq!(run("module edit"), (0, 2), "the check reruns");
}

fn module_lock(harness: &Harness) -> String {
    fs::read_to_string(harness.workspace.join("MODULE.bazel.lock")).expect("lock")
}

#[test]
fn generate_check_fails_a_stale_module_lock_without_writing_it() {
    for (name, recorded, want, steps) in [
        ("stale", "fresh\n", 1i32, vec![vec!["tidy"], vec!["deps"]]),
        ("current", "kept\n", 0i32, vec![vec!["tidy"]]),
    ] {
        let harness =
            module_lock_workspace(&format!("generate-module-lock-{name}"), "check", recorded);
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, want, "{name}: {out}{err}");
        assert_eq!(
            err.contains("MODULE.bazel.lock is stale"),
            want == 1i32,
            "{name}: {err}"
        );
        assert_eq!(module_lock(&harness), "kept\n", "{name}");
        let argvs = harness.build_argv.borrow();
        let mods: Vec<_> = argvs
            .iter()
            .filter(|argv| argv.iter().any(|arg| arg == "mod"))
            .collect();
        let ran: Vec<Vec<&str>> = mods
            .iter()
            .map(|argv| {
                let at = argv.iter().position(|arg| arg == "mod").expect("mod");
                argv.get(at + 1..)
                    .expect("subcommand")
                    .iter()
                    .map(String::as_str)
                    .filter(|arg| *arg != "--lockfile_mode=error")
                    .collect()
            })
            .collect();
        assert_eq!(ran, steps, "{name}: {argvs:?}");
        assert!(
            mods.iter()
                .all(|argv| argv.iter().any(|arg| arg == "--lockfile_mode=error")
                    && !argv.iter().any(|arg| arg.starts_with("--config="))),
            "{name}: {mods:?}"
        );
    }
}

#[test]
fn module_lock_commands_fetch_with_the_run_remote_downloader_and_configs() {
    let harness = module_lock_workspace("generate-module-lock-fetch", "check", "fresh\n");
    let (code, out, err) = harness.run(&[
        "generate",
        "--",
        "--config=ci",
        "--experimental_remote_downloader=grpcs://cache.example",
        "--credential_helper=cache.example=/helper.sh",
        "--allow_analysis_cache_discard=false",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    let argvs = harness.build_argv.borrow();
    let mods: Vec<_> = argvs
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == "mod"))
        .collect();
    assert_eq!(mods.len(), 2, "{argvs:?}");
    for argv in &mods {
        for kept in [
            "--config=ci",
            "--experimental_remote_downloader=grpcs://cache.example",
            "--credential_helper=cache.example=/helper.sh",
        ] {
            assert!(argv.iter().any(|arg| arg == kept), "{kept}: {argv:?}");
        }
        assert!(
            !argv
                .iter()
                .any(|arg| arg.starts_with("--allow_analysis_cache_discard")
                    || arg.contains("dx_build_")),
            "{argv:?}"
        );
    }
}

#[test]
fn generate_apply_below_the_root_refreshes_the_lock_without_tidying() {
    for (name, scope, root_steps) in [("narrow", "//sub:all", false), ("root", "//...", true)] {
        let harness = module_lock_workspace(
            &format!("generate-module-lock-apply-{name}"),
            "default",
            "kept\n",
        );
        harness.write_source("sub/BUILD.bazel", "");
        let (code, out, err) = harness.run(&["generate", "--apply", scope]);
        assert_eq!(code, 0i32, "{name}: {out}{err}");
        let argvs = harness.build_argv.borrow();
        let mods: Vec<_> = argvs
            .iter()
            .filter(|argv| argv.iter().any(|arg| arg == "mod"))
            .collect();
        assert!(
            mods.iter()
                .any(|argv| argv.iter().any(|arg| arg == "--lockfile_mode=update")),
            "{name}: {mods:?}"
        );
        assert_eq!(
            mods.iter().any(|argv| argv.iter().any(|arg| arg == "tidy")),
            root_steps,
            "{name}: {mods:?}"
        );
    }
}

#[test]
fn generate_checks_the_module_lock_when_the_scope_reaches_a_crate_input() {
    let module = "module(name = \"app\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//sub:Cargo.lock\", cargo_toml = \"//sub:Cargo.toml\")\nuse_repo(crate, \"crates\")\n";
    for (name, scope, apply, checked) in [
        ("crate package", "//sub:all", false, true),
        ("crate package applied", "//sub:all", true, false),
        ("other package", "//other:all", false, false),
        ("other package applied", "//other:all", true, false),
    ] {
        let harness = module_lock_workspace(
            &format!("generate-module-lock-crates-{}", name.replace(' ', "-")),
            if apply { "default" } else { "check" },
            "kept\n",
        );
        harness.write_source("MODULE.bazel", module);
        harness.write_source("sub/BUILD.bazel", "");
        harness.write_source("sub/Cargo.toml", "[package]\nname = \"sub\"\n");
        harness.write_source("other/BUILD.bazel", "");
        let mut args = vec!["generate"];
        if apply {
            args.push("--apply");
        }
        args.push(scope);
        let (code, out, err) = harness.run(&args);
        assert_eq!(code, 0i32, "{name}: {out}{err}");
        let build_commands = harness.build_argv.borrow();
        let mods: Vec<_> = build_commands
            .iter()
            .filter(|argv| argv.iter().any(|arg| arg == "mod"))
            .collect();
        assert_eq!(
            mods.iter()
                .any(|argv| argv.iter().any(|arg| arg == "--lockfile_mode=error")),
            checked,
            "{name}: {mods:?}"
        );
        assert_eq!(
            mods.iter()
                .any(|argv| argv.iter().any(|arg| arg == "--lockfile_mode=update")),
            apply,
            "{name}: {mods:?}"
        );
        assert!(
            !mods.iter().any(|argv| argv.iter().any(|arg| arg == "tidy")),
            "{name}: {mods:?}"
        );
    }
}
