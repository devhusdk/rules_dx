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
    let events = Stream::of(&out);
    assert_eq!(events.started()["mode"], "default", "{out}");
    let changes = events.changes();
    assert!(!changes.is_empty(), "{out}");
    assert!(
        changes
            .iter()
            .all(|change| change["effect"] == "applied" && change.get("edits").is_none()),
        "{out}"
    );
    assert!(events.codes().contains(&"ignored_import"), "{out}");
    let finished = events.finished();
    assert_eq!(finished["results_complete"], true, "{out}");
    assert_eq!(
        finished["changes"],
        serde_json::json!({"applied": 1, "create": 0, "modify": 1, "refused": 0}),
        "{out}"
    );
    assert_eq!(finished["exit_code"], 0i32, "{out}");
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
    let module = module_of(&harness);
    let lock = format!("//:{}", Ecosystem::Npm.lockfile());
    assert!(
        module
            .npm_translate_locks()
            .expect("npm locks")
            .iter()
            .any(|npm| npm.pnpm_lock == Some(lock.as_str())),
        "{}",
        module.source()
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

pub(super) fn module_lock_workspace(name: &str, mode: &str, recorded: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    harness.write_source("MODULE.bazel.lock", "{}\n");
    harness.intended = Some(intended_witness(mode, true, "", ""));
    harness.recorded_lock = Some(recorded.as_bytes().to_vec());
    harness
}

pub(super) fn write_settled(harness: &Harness, path: &str, text: &str) {
    dx_test_scratch::write_settled(&harness.workspace, path, text).expect("write");
}

enum Change {
    Write(&'static str, &'static str),
    Remove(&'static str),
    Link(&'static str),
}

#[test]
fn a_clean_check_is_not_rerun_until_an_input_changes() {
    let harness = module_lock_workspace("generate-clean-stamp", "check", "{}\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    write_settled(&harness, "pkg/defs.bzl", "");
    write_settled(&harness, "pkg/a.py", "x = 1\n");
    let linked = dx_test_scratch::tempdir("dx-generate-linked-");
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
    for (label, change) in [
        ("new source", Change::Write("pkg/b.py", "y = 1\n")),
        ("deleted source", Change::Remove("pkg/a.py")),
        ("linked directory", Change::Link("linked")),
        (
            "file below a linked directory",
            Change::Write("linked/c.py", "z = 1\n"),
        ),
    ] {
        let before = launches();
        match change {
            Change::Write(path, text) => write_settled(&harness, path, text),
            Change::Remove(path) => {
                fs::remove_file(harness.workspace.join(path)).expect("remove");
            }
            Change::Link(path) => {
                dx_os_sys_core::fs::link_dir(linked.path(), &harness.workspace.join(path))
                    .expect("link");
            }
        }
        run(label);
        assert!(launches() > before, "{label} reruns generate");
        let settled = launches();
        run(label);
        assert_eq!(launches(), settled, "{label}: the next check is skipped");
    }
    let before = launches();
    write_settled(&harness, "MODULE.bazel.lock", "{}\n\n");
    let (code, out, err) = harness.run(&["generate"]);
    assert_ne!(code, 0i32, "a lock edited by hand is stale: {out}{err}");
    assert!(launches() > before, "MODULE.bazel.lock reruns generate");
    write_settled(&harness, "MODULE.bazel.lock", "{}\n");
    let outside = dx_test_scratch::tempdir("dx-generate-outside-rc-");
    let rc = outside.path().join("extra.rc");
    dx_test_scratch::write_settled(outside.path(), "extra.rc", "build --jobs=1\n").expect("rc");
    write_settled(
        &harness,
        ".bazelrc",
        &format!("import {}\n", rc.display().to_string().replace('\\', "/")),
    );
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
fn a_clean_check_reruns_when_the_rc_in_the_home_of_the_runner_changes() {
    let harness = module_lock_workspace("generate-clean-home-rc", "check", "{}\n");
    let launches = || {
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 0i32, "{out}{err}");
        harness.build_argv.borrow().len()
    };
    let first = launches();
    assert_eq!(launches(), first, "an unchanged home launches nothing");
    dx_test_scratch::write_settled(&harness.home(), ".bazelrc", "build --jobs=2\n").expect("rc");
    assert!(launches() > first, "a new rc in the home reruns generate");
}

#[test]
fn a_clean_check_of_one_request_does_not_stand_for_another() {
    let harness = module_lock_workspace("generate-clean-request", "check", "{}\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    let launches = || harness.build_argv.borrow().len();
    for words in [
        &["generate"][..],
        &["generate", "//pkg/..."],
        &["generate", "--", "--jobs=3"],
        &["generate", "--bazel-startup-option=--output_base=/slot/ob"],
    ] {
        for launched in [true, false] {
            let before = launches();
            let (code, out, err) = harness.run(words);
            assert_eq!(code, 0i32, "{words:?}: {out}{err}");
            assert_eq!(launches() > before, launched, "{words:?}");
        }
    }
}

#[test]
fn a_piped_check_replays_the_clean_check_of_a_terminal() {
    let harness = module_lock_workspace("generate-clean-piped", "check", "{}\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    let launches = || harness.build_argv.borrow().len();
    let (code, out, err) = harness.run(&["generate"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let first = launches();
    let mut piped = harness.parse_words(&["generate"], false).expect("parse");
    piped.piped = true;
    let runner = harness.runner();
    let (mut piped_out, mut piped_err) = (Vec::new(), Vec::new());
    let piped_code = harness.run_streams(&piped, &runner, &mut piped_out, &mut piped_err);
    assert_eq!(piped_code, 0i32, "{}", String::from_utf8_lossy(&piped_err));
    assert_eq!(launches(), first, "a piped check launches nothing");
}

#[test]
fn a_clean_check_skips_the_wiring_and_probes_no_resolver_again() {
    let (mut harness, hub) = Harness::composer_lock("generate-clean-notes");
    write_settled(&harness, &format!("php/{}", hub.manifest), "{}");
    harness.intended = Some(intended_witness("check", true, "", ""));
    let mut launches = Vec::new();
    for label in ["first", "second"] {
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 0i32, "{label}: {out}{err}");
        assert!(!err.contains("lock of web"), "{label}: {err}");
        launches.push((
            harness.build_argv.borrow().len(),
            harness.query.calls.borrow().len(),
        ));
    }
    assert_eq!(launches[1], launches[0], "the second check is a clean hit");
}
#[test]
fn a_clean_record_keeps_the_notes_around_the_lock_checks() {
    let mut wiring = Wiring::default();
    let mut err = Vec::new();
    for note in ["before", "lock", "after"] {
        wiring.info(&mut err, note.to_owned());
    }
    let mut owned = NoticeEvent::info(NoticeCode::AncestorOwned, "listed by //pkg:all");
    owned.path = Some("pkg/sub".to_owned());
    owned.labels = Some(vec!["//pkg:all".to_owned()]);
    owned.fix = Some((
        "pkg/BUILD.bazel".to_owned(),
        "# gazelle:dx_ignore_import python gone".to_owned(),
    ));
    let host = BTreeSet::from(["FILE:/etc/sdk.conf ENOENT".to_owned()]);
    let body = clean_body(&wiring, 1..2, core::slice::from_ref(&owned), host.clone());
    let recorded = recorded_run(&body).expect("a clean record");
    assert_eq!(recorded.before, ["before"]);
    assert_eq!(recorded.after, ["after"]);
    assert_eq!(recorded.host, host);
    assert_eq!(recorded.notices, [owned]);
    let renamed = String::from_utf8(body)
        .expect("a text record")
        .replace("ancestor_owned", "no_such_code");
    assert_eq!(
        recorded_run(renamed.as_bytes()),
        None,
        "a record with a code this dx does not know"
    );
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
    let mut intended: serde_json::Value = serde_json::from_slice(&intended_witness(
        "check",
        true,
        "",
        &intended_ignored("pkg", "python", "rpds"),
    ))
    .expect("witness JSON");
    intended["names_taken"] = serde_json::json!([{
        "path": "pkg/a.py",
        "language": "python",
        "message": "pkg/a.py gets no python_binary",
    }]);
    intended["missing_mains"] = serde_json::json!([{
        "path": "pkg/BUILD.bazel",
        "message": "python_binary \"b\" in pkg/BUILD.bazel is broken",
    }]);
    intended["lost_deps"] = serde_json::json!([{
        "path": "pkg/BUILD.bazel",
        "message": "python_binary \"old\" is deleted from pkg/BUILD.bazel",
    }]);
    intended["dep_notices"] = serde_json::json!([{
        "path": "pkg/BUILD.bazel",
        "message": "python_library \"lib\" in pkg/BUILD.bazel does not need \":old\"",
    }]);
    intended["skipped_files"] = serde_json::json!([{
        "path": "pkg/helper.dart",
        "message": "pkg/helper.dart is in no target",
    }]);
    intended["unchecked_files"] = serde_json::json!([
        {"path": "pkg/c.py", "reason": "unreadable", "rule": "app \"c\""},
        {"path": "pkg/d.py", "reason": "third_party", "rule": "py_library \"d\""},
        {"path": "pkg/e.json", "reason": "foreign_schema", "rule": "//schemas:e.json"},
    ]);
    intended["unused_directives"] = serde_json::json!([{
        "path": "pkg/BUILD.bazel",
        "line": 1i32,
        "directive": "# gazelle:exclude gone",
    }]);
    harness.intended = Some(intended.to_string().into_bytes());
    write_settled(&harness, "pkg/BUILD.bazel", "# gazelle:exclude gone\n");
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
    let codes: Vec<_> = first_notices.iter().map(|event| &event["code"]).collect();
    assert_eq!(
        codes,
        [
            "ignored_import",
            "name_taken",
            "missing_main",
            "lost_deps",
            "dep_notice",
            "skipped_file",
            "unreadable_sources",
            "third_party_file",
            "foreign_schema",
            "unused_directive"
        ],
        "{first_out}"
    );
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

fn assert_fails_until_the_build_file_is_edited(
    workspace: &str,
    list: &str,
    item: &serde_json::Value,
    message: &str,
) {
    let named = |mode: &str| {
        let mut intended: serde_json::Value =
            serde_json::from_slice(&intended_witness(mode, true, "", "")).expect("witness");
        intended[list] = serde_json::json!([item]);
        intended.to_string().into_bytes()
    };
    let mut harness = module_lock_workspace(workspace, "check", "{}\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    harness.intended = Some(named("default"));
    let (applied, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(applied, 0i32, "{out}{err}");
    harness.intended = Some(named("check"));
    for label in ["after the apply", "again"] {
        let (code, checked, checked_err) = harness.run(&["generate"]);
        assert_eq!(code, 1i32, "{label}: {checked}{checked_err}");
        assert!(checked.contains(message), "{checked}");
    }
    harness.intended = Some(intended_witness("check", true, "", ""));
    let (edited, clean_out, clean_err) = harness.run(&["generate"]);
    assert_eq!(edited, 0i32, "{clean_out}{clean_err}");
}

#[test]
fn an_unused_resolve_line_fails_every_check_until_it_is_deleted() {
    assert_fails_until_the_build_file_is_edited(
        "generate-unused-resolve",
        "unused_directives",
        &serde_json::json!({
            "path": "pkg/BUILD.bazel",
            "line": 1i32,
            "directive": "# gazelle:resolve python gone //x:gone",
            "affects_targets": true,
        }),
        "does nothing; delete the line",
    );
}

#[test]
fn a_target_with_unreadable_sources_fails_every_check_until_it_lists_them() {
    assert_fails_until_the_build_file_is_edited(
        "generate-unreadable-target",
        "unchecked_files",
        &serde_json::json!({
            "path": "pkg/BUILD.bazel",
            "reason": "unreadable_target",
            "rule": "python_library \"lib\"",
        }),
        "dx cannot read which sources python_library \"lib\" builds",
    );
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
fn every_rust_edit_reruns_generate_and_the_module_check() {
    let harness = module_lock_workspace("generate-rust-stamp", "check", "{}\n");
    write_settled(&harness, "pkg/BUILD.bazel", "");
    write_settled(&harness, "pkg/lib.rs", "use serde::Serialize;\nfn f() {}\n");
    let run = |label: &str| {
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 0i32, "{label}: {out}{err}");
        (harness.build_argv.borrow().len(), module_launches(&harness))
    };
    let (first, first_mods) = run("first");
    assert!(first_mods > 0, "the first check reads the module graph");
    assert_eq!(
        run("again"),
        (first, first_mods),
        "an unchanged workspace launches nothing"
    );

    for (path, text) in [
        (
            "pkg/lib.rs",
            "// note\nuse serde::Serialize;\nfn f() {} /* x */\n",
        ),
        ("pkg/lib.rs", "use serde::Deserialize;\nfn f() {}\n"),
        ("pkg/new.rs", "fn g() {}\n"),
        ("pkg/a.py", "x = 1\n"),
        ("MODULE.bazel", "module(name = \"app\", version = \"1\")\n"),
        (".bazelrc", "common --registry=file:///r\n"),
        (".bazelversion", "9.4.0\n"),
        ("pkg/Cargo.toml", "[package]\n"),
    ] {
        let (before, before_mods) = run("before");
        write_settled(&harness, path, text);
        let (after, after_mods) = run(path);
        assert!(after > before, "{path} reruns generate");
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
fn a_clean_tidy_proves_the_lock_current_on_every_run() {
    let harness = module_lock_workspace("generate-tidy-stamp", "check", "{}\n");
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
    write_settled(
        &harness,
        "MODULE.bazel",
        "module(name = \"app\", version = \"1\")\n",
    );
    assert_eq!(run("module edit"), (0, 2), "bazel is asked again");
}

fn module_lock(harness: &Harness) -> String {
    fs::read_to_string(harness.workspace.join("MODULE.bazel.lock")).expect("lock")
}

#[test]
fn generate_check_fails_a_stale_module_lock_without_writing_it() {
    for (name, recorded, want, steps) in [
        ("stale", "fresh\n", 1i32, vec![vec!["tidy", "--diff"]]),
        ("current", "{}\n", 0i32, vec![vec!["tidy", "--diff"]]),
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
        assert_eq!(module_lock(&harness), "{}\n", "{name}");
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
        "--remote_downloader=grpcs://cache.example",
        "--credential_helper=cache.example=/helper.sh",
        "--allow_analysis_cache_discard=false",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    let argvs = harness.build_argv.borrow();
    let mods: Vec<_> = argvs
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == "mod"))
        .collect();
    assert!(!mods.is_empty(), "{argvs:?}");
    for argv in &mods {
        for kept in [
            "--config=ci",
            "--remote_downloader=grpcs://cache.example",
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
            "{}\n",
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
fn a_scope_below_the_root_checks_the_module_lock_without_tidying() {
    let module = "module(name = \"app\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//sub:Cargo.lock\", cargo_toml = \"//sub:Cargo.toml\")\nuse_repo(crate, \"crates\")\n";
    let tidy_check: &[(&str, &str)] = &[("tidy", "error")];
    let refresh: &[(&str, &str)] = &[("deps", "update")];
    for (name, scope, apply, recorded, want, steps) in [
        (
            "crate package",
            "//sub:all",
            false,
            "{}\n",
            0i32,
            tidy_check,
        ),
        (
            "crate package stale",
            "//sub:all",
            false,
            "fresh\n",
            1i32,
            tidy_check,
        ),
        (
            "crate package applied",
            "//sub:all",
            true,
            "{}\n",
            0i32,
            refresh,
        ),
        (
            "other package",
            "//other:all",
            false,
            "{}\n",
            0i32,
            tidy_check,
        ),
        (
            "other package stale",
            "//other:all",
            false,
            "fresh\n",
            1i32,
            tidy_check,
        ),
        (
            "other package applied",
            "//other:all",
            true,
            "{}\n",
            0i32,
            refresh,
        ),
    ] {
        let harness = module_lock_workspace(
            &format!("generate-module-lock-crates-{}", name.replace(' ', "-")),
            if apply { "default" } else { "check" },
            recorded,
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
        assert_eq!(code, want, "{name}: {out}{err}");
        assert_eq!(
            fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("module"),
            module,
            "{name}"
        );
        if !apply {
            assert_eq!(module_lock(&harness), "{}\n", "{name}");
        }
        let build_commands = harness.build_argv.borrow();
        let ran: Vec<(&str, &str)> = build_commands
            .iter()
            .filter_map(|argv| {
                let at = argv.iter().position(|arg| arg == "mod")?;
                let mode = argv
                    .iter()
                    .find_map(|arg| arg.strip_prefix("--lockfile_mode="))?;
                Some((argv.get(at + 1)?.as_str(), mode))
            })
            .collect();
        assert_eq!(ran, steps, "{name}: {build_commands:?}");
    }
}

fn cargo_members(name: &str, mode: &str, lock: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    harness.write_source("Cargo.toml", "[workspace]\nmembers = [\"gone\"]\n");
    harness.write_source("Cargo.lock", lock);
    harness.write_source("tool/Cargo.toml", "[package]\nname = \"tool\"\n");
    harness.intended = Some(intended_witness(mode, true, "", ""));
    harness
}

fn cargo_updates(harness: &Harness) -> Vec<Vec<String>> {
    harness
        .build_argv
        .borrow()
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == "--workspace"))
        .cloned()
        .collect()
}

fn root_manifest(harness: &Harness) -> String {
    fs::read_to_string(harness.workspace.join("Cargo.toml")).expect("manifest")
}

#[test]
fn generate_check_reports_the_cargo_members_and_writes_nothing() {
    let harness = cargo_members("generate-members-check", "check", "version = 4\n");
    let (code, out, err) = harness.run(&["generate"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains(
            "Cargo.toml members are out of date: add tool; drop gone; run dx generate --apply"
        ),
        "{err}"
    );
    assert_eq!(
        root_manifest(&harness),
        "[workspace]\nmembers = [\"gone\"]\n"
    );
    assert_eq!(cargo_updates(&harness), Vec::<Vec<String>>::new());
}

#[test]
fn generate_apply_writes_the_cargo_members_and_updates_the_lock() {
    for (lock, updates) in [("version = 4\n", true), ("", false)] {
        let harness = cargo_members("generate-members-apply", "default", lock);
        let (_, out, err) = harness.run(&["generate", "--apply"]);
        assert!(
            err.contains("wrote Cargo.toml members: add tool; drop gone"),
            "{out}{err}"
        );
        assert_eq!(
            root_manifest(&harness),
            "[workspace]\nmembers = [\"tool\"]\n"
        );
        let manifest = harness.workspace.join("Cargo.toml").display().to_string();
        let cargo = std::env::temp_dir()
            .join(dx_env_vars::CARGO_BIN)
            .display()
            .to_string();
        let expected = vec![vec![
            cargo,
            "update".to_owned(),
            "--workspace".to_owned(),
            "--manifest-path".to_owned(),
            manifest,
        ]];
        assert_eq!(
            cargo_updates(&harness),
            if updates { expected } else { Vec::new() },
            "{lock}"
        );
        let seen = harness.seen_env.borrow();
        assert_eq!(
            seen.iter().filter(|env| env.contains(&proxy())).count(),
            usize::from(updates),
            "{lock}{seen:?}"
        );
    }
}

#[test]
fn generate_names_the_submodule_to_check_out_and_keeps_its_member() {
    let harness = cargo_members("generate-members-submodule", "default", "");
    harness.write_source(".gitmodules", "[submodule \"gone\"]\n\tpath = gone\n");
    harness.write_source(
        "Cargo.toml",
        "[workspace]\nmembers = [\"gone\", \"tool\"]\n",
    );
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(
        err.contains("run git submodule update --init gone"),
        "{out}{err}"
    );
    assert_eq!(
        root_manifest(&harness),
        "[workspace]\nmembers = [\"gone\", \"tool\"]\n"
    );
}

#[test]
fn a_failed_lock_update_leaves_the_cargo_members_as_they_were() {
    let mut harness = cargo_members("generate-members-fail", "default", "version = 4\n");
    harness.bazel_code = 101i32;
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(
        err.contains("Cargo.toml members not written (add tool; drop gone): Cargo.lock: cargo update --workspace exited 101"),
        "{err}"
    );
    assert_eq!(
        root_manifest(&harness),
        "[workspace]\nmembers = [\"gone\"]\n"
    );
}

#[test]
fn unresolved_imports_after_a_failed_lock_point_back_at_the_lock() {
    let error =
        r#"{"language":"rust","kind":"unresolved_import","import":"serde","message":"no crate"}"#;
    for (exit, expected) in [(101i32, true), (0i32, false)] {
        let mut harness = cargo_members("generate-members-unresolved", "default", "version = 4\n");
        harness.bazel_code = exit;
        harness.intended = Some(intended_witness_failed("default", error));
        let (code, out, err) = harness.run(&["generate", "--apply"]);
        assert_ne!(code, 0i32, "{out}{err}");
        assert_eq!(
            err.contains("fix the failed step above first: 1 unresolved imports"),
            expected,
            "{err}"
        );
    }
}

#[test]
fn generate_updates_a_lock_that_an_interrupted_run_left_behind() {
    let root = "[workspace]\nmembers = [\"tool\"]\n";
    let module = "module(name = \"app\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\nuse_repo(crate, \"crates\")\n";
    let tool = "[[package]]\nname = \"tool\"\nversion = \"0.0.0\"\n";
    let gone = "[[package]]\nname = \"gone\"\nversion = \"0.0.0\"\n";
    for (lock, stale) in [
        ("version = 4\n".to_owned(), true),
        (format!("version = 4\n\n{gone}\n{tool}"), true),
        (format!("version = 4\n\n{tool}"), false),
    ] {
        let check = cargo_members("generate-stale-lock-check", "check", &lock);
        check.write_source("Cargo.toml", root);
        check.write_source("MODULE.bazel", module);
        check.write_source("tool/BUILD.bazel", "");
        let (code, out, err) = check.run(&["generate"]);
        assert_eq!(code == 1i32, stale, "{lock}{out}{err}");
        assert_eq!(
            err.contains(
                "Cargo.lock is out of step with the Cargo manifests; run dx generate --apply"
            ),
            stale,
            "{lock}{err}"
        );
        assert_eq!(cargo_updates(&check), Vec::<Vec<String>>::new());

        let apply = cargo_members("generate-stale-lock-apply", "default", &lock);
        apply.write_source("Cargo.toml", root);
        apply.write_source("MODULE.bazel", module);
        let (_, apply_out, apply_err) = apply.run(&["generate", "--apply"]);
        assert_eq!(
            cargo_updates(&apply).len(),
            usize::from(stale),
            "{lock}{apply_out}{apply_err}"
        );
        assert_eq!(root_manifest(&apply), root);
    }
}

#[test]
fn the_cargo_members_are_not_written_before_the_tools_are_built() {
    let mut harness = cargo_members("generate-members-tools", "default", "version = 4\n");
    let _pinned = harness.pinned_tools.remove(dx_env_vars::RUSTC_BIN);
    harness.bazel_code = 1i32;
    let written = std::time::UNIX_EPOCH + core::time::Duration::from_hours(24);
    fs::File::options()
        .write(true)
        .open(harness.workspace.join("Cargo.toml"))
        .and_then(|file| file.set_modified(written))
        .expect("age the manifest");
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(err.contains("Cargo.toml members not written"), "{err}");
    let modified = fs::metadata(harness.workspace.join("Cargo.toml"))
        .and_then(|meta| meta.modified())
        .expect("manifest time");
    assert_eq!(modified, written);
}

#[test]
fn unplaced_imports_are_listed_only_when_every_lock_is_written() {
    let notice = |message: &str| NoticeEvent::warning(NoticeCode::WiringFailed, message.to_owned());
    let mut unplaced = notice("unresolved import Acme.Tools");
    unplaced.fix = Some((
        "BUILD.bazel".to_owned(),
        "# gazelle:dx_ignore_import php Acme.Tools".to_owned(),
    ));
    let other = notice("another notice");
    let mut kept = vec![unplaced, other.clone()];
    let written = [NoticeEvent::info(NoticeCode::Wiring, "locked".to_owned())];
    assert_eq!(leave_out_unplaced(&mut kept, &written), 0);
    assert_eq!(kept.len(), 2);
    let failed = [notice("lock of composer not written")];
    assert_eq!(leave_out_unplaced(&mut kept, &failed), 1);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].message, other.message);
}
