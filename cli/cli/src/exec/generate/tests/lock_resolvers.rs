use super::*;

fn cargo_workspace(name: &str, mode: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    harness.write_source(manifest_of(Ecosystem::Cargo), "[package]\nname = \"app\"\n");
    harness.intended = Some(intended_witness(mode, true, "", ""));
    harness
}

#[test]
fn generate_apply_seeds_cargo_lock_with_the_hermetic_cargo() {
    let harness = cargo_workspace("generate-seed-cargo", "default");
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let module = module_of(&harness);
    let lock = format!("//:{}", Ecosystem::Cargo.lockfile());
    assert!(
        module
            .cargo_hubs()
            .expect("cargo hubs")
            .iter()
            .any(|hub| hub.cargo_lock == Some(lock.as_str())),
        "{}",
        module.source()
    );
    let builds = harness.build_argv.borrow();
    let run = builds
        .iter()
        .position(|argv| argv.contains(&backend::cargo_label("rules_dx")))
        .expect("cargo run");
    let manifest = harness
        .workspace
        .join(manifest_of(Ecosystem::Cargo))
        .display()
        .to_string();
    assert!(
        builds[run].ends_with(&[
            "generate-lockfile".to_owned(),
            "--manifest-path".to_owned(),
            manifest
        ]),
        "{builds:?}"
    );
    assert_eq!(
        harness.seen_env.borrow()[run],
        Vec::<(String, String)>::new()
    );
    assert!(
        err.contains(&format!(
            "dx: {} is still empty after cargo generate-lockfile; run dx generate --apply again",
            Ecosystem::Cargo.lockfile()
        )),
        "{err}"
    );
    assert!(!err.contains("dx init"), "{err}");
}

#[test]
fn generate_apply_runs_the_maven_resolver_for_a_missing_lock() {
    let mut harness = Harness::new("generate-maven-lock");
    let hub = dx_families::hub("maven").expect("setup.hubs entry maven");
    harness.write_source(&hub.manifest, "");
    harness.write_source("BUILD.bazel", "");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let resolver = hub.resolver.as_deref().expect("resolver");
    let builds = harness.build_argv.borrow();
    let run = builds
        .iter()
        .find(|argv| argv.iter().any(|arg| arg == resolver))
        .expect("maven resolver run");
    assert!(run.iter().any(|arg| arg == "run"), "{builds:?}");
    assert!(
        err.contains(&format!(
            "dx: {} is still empty",
            hub.lock.as_deref().unwrap_or("")
        )),
        "{err}"
    );
}

fn lock_set(name: &str, ecosystem: &str, manifest: &str) -> (Harness, &'static dx_families::Hub) {
    let mut harness = Harness::new(name);
    let hub = dx_families::hub(ecosystem).expect("setup.hubs entry");
    harness.write_source(
        "MODULE.bazel",
        &format!(
            "{e} = use_extension(\"{x}\", \"{e}\")\n{e}.{tag}(name = \"web\", lock = \"//php:{lock}\")\n",
            e = hub.ecosystem,
            x = hub.extension,
            tag = hub.tag.as_deref().expect("tag"),
            lock = hub.lock.as_deref().expect("lock"),
        ),
    );
    harness.write_source(&format!("php/{}", hub.manifest), manifest);
    harness.write_source("BUILD.bazel", "");
    harness.intended = Some(intended_witness("check", true, "", ""));
    harness.generate_code = Some(0i32);
    (harness, hub)
}

pub(super) fn composer_set(name: &str) -> (Harness, &'static dx_families::Hub) {
    lock_set(name, "composer", "{}")
}

fn resolver_runs(harness: &Harness, resolver: &str) -> Vec<Vec<String>> {
    harness
        .build_argv
        .borrow()
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == resolver))
        .filter(|argv| argv.iter().any(|arg| arg == "--dir"))
        .cloned()
        .collect()
}

#[test]
fn check_leaves_the_lock_to_the_build_and_runs_no_resolver() {
    let (mut harness, hub) = composer_set("check-lock-to-build");
    harness.app_code = Some(1i32);
    let (code, out, err) = harness.run(&["check"]);
    let resolver = hub.resolver.as_deref().expect("resolver");
    assert!(resolver_runs(&harness, resolver).is_empty(), "{out}{err}");
    assert!(harness.query.calls.borrow().is_empty(), "no resolver probe");
    assert!(!err.contains("lock of web"), "{code}{err}");
    let seen = harness.seen_env.borrow();
    let sets = seen
        .iter()
        .flatten()
        .find_map(|pair| (pair.0 == GENERATE_ENV_LOCK_SETS).then_some(pair.1.as_str()));
    assert_eq!(
        sets,
        Some(r#"[{"dir":"php","ecosystem":"composer","name":"web"}]"#),
        "{seen:?}"
    );
}
fn carries_after(argv: &[String], verb: &str, options: &[String]) -> bool {
    argv.iter().position(|arg| arg == verb).is_some_and(|at| {
        argv.get(at.saturating_add(1)..)
            .is_some_and(|rest| rest.windows(options.len()).any(|run| run == options))
    })
}

#[test]
fn lock_resolvers_carry_the_bazel_options_after_the_double_dash() {
    let options = vec![
        "--config=dx_build_dev".to_owned(),
        "--config=ci".to_owned(),
        "--jobs=3".to_owned(),
    ];
    for words in [
        ["generate", "--apply", "--", "--config=ci", "--jobs=3"],
        ["check", "--apply", "--", "--config=ci", "--jobs=3"],
    ] {
        let (mut harness, hub) = composer_set(&format!("lock-options-{}", words[0]));
        harness.intended = Some(intended_witness("default", true, "", ""));
        let resolver = hub.resolver.as_deref().expect("resolver");
        let (_, out, err) = harness.run(&words);
        let builds: Vec<Vec<String>> = harness
            .build_argv
            .borrow()
            .iter()
            .filter(|argv| argv.last().map(String::as_str) == Some(resolver))
            .cloned()
            .collect();
        assert_eq!(builds.len(), 1, "{words:?}\n{out}{err}");
        assert!(carries_after(&builds[0], "build", &options), "{builds:?}");
        let runs = resolver_runs(&harness, resolver);
        assert_eq!(runs.len(), 1, "{words:?}\n{out}{err}");
        assert!(carries_after(&runs[0], "run", &options), "{runs:?}");
        let dir = harness.workspace.join("php");
        assert!(
            runs[0].ends_with(&[
                resolver.to_owned(),
                "--".to_owned(),
                "--dir".to_owned(),
                dir.to_string_lossy().into_owned(),
            ]),
            "{runs:?}"
        );
        let queries = harness.query.calls.borrow();
        let cquery = queries
            .iter()
            .find(|argv| argv.last().map(String::as_str) == Some(resolver))
            .expect("compatibility cquery");
        assert!(carries_after(cquery, "cquery", &options), "{cquery:?}");
    }
}
#[test]
fn generate_apply_skips_the_resolver_for_a_missing_lock_when_incompatible() {
    let mut harness = Harness::new("generate-lock-seed-incompatible");
    let hub = dx_families::hub("maven").expect("setup.hubs entry maven");
    harness.write_source(&hub.manifest, "");
    harness.write_source("BUILD.bazel", "");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let resolver = hub.resolver.as_deref().expect("resolver");
    harness
        .query
        .script_stdout(&format!("@{resolver}:lock incompatible\n"));
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    let builds = harness.build_argv.borrow();
    assert!(
        !builds
            .iter()
            .any(|argv| argv.iter().any(|arg| arg == resolver)),
        "{builds:?}\n{out}{err}"
    );
    assert!(
        err.contains(&format!("{resolver} is incompatible with this platform")),
        "{err}"
    );
}

#[test]
fn a_crashed_lock_tools_probe_fails_the_apply() {
    for code in [33i32, 37i32] {
        let (harness, hub) = composer_set(&format!("check-lock-probe-{code}"));
        let resolver = hub.resolver.as_deref().expect("resolver");
        harness
            .query
            .script_failure(code, "FATAL: bazel ran out of memory and crashed\n");
        let (exit, out, err) = harness.run(&["check", "--apply"]);
        assert_ne!(exit, 0i32, "probe exit {code}\n{out}{err}");
        assert!(
            err.contains(&format!(
                "lock of web not written: {resolver} has no probe answer: bazel cquery exited {code}"
            )),
            "probe exit {code}\n{err}"
        );
        assert!(resolver_runs(&harness, resolver).is_empty(), "{err}");
    }
}
fn launcher_path(resolver: &str) -> String {
    format!(
        "bazel-out/bin/{}",
        resolver.trim_start_matches("@rules_dx//")
    )
}

fn script_launchers(harness: &Harness, resolvers: &[&str]) {
    let lines = resolvers.iter().fold(String::new(), |mut out, resolver| {
        writeln!(out, "@{resolver}:lock {}", launcher_path(resolver)).unwrap_or_default();
        out
    });
    harness.query.script_stdout(&lines);
    *harness.query.info.borrow_mut() = Some(QueryResult {
        code: Some(0i32),
        stderr: Vec::new(),
        stdout: b"/exec/root\n".to_vec(),
    });
}

fn launcher_of(resolver: &str) -> String {
    dx_tool_resolve::join_under("/exec/root", &launcher_path(resolver))
        .to_string_lossy()
        .into_owned()
}

#[test]
fn apply_runs_the_built_launcher_without_bazel_run() {
    let (mut harness, hub) = composer_set("apply-lock-launcher");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let resolver = hub.resolver.as_deref().expect("resolver");
    script_launchers(&harness, &[resolver]);
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    assert!(!err.contains("lock of web"), "{out}{err}");
    let dir = harness.workspace.join("php").to_string_lossy().into_owned();
    let launcher = launcher_of(resolver);
    let builds = harness.build_argv.borrow();
    let at = builds
        .iter()
        .position(|argv| argv.first() == Some(&launcher))
        .expect("launcher run");
    assert_eq!(builds[at], [launcher, "--dir".to_owned(), dir]);
    drop(builds);
    assert!(
        resolver_runs(&harness, resolver).is_empty(),
        "the resolver does not run"
    );
    let workspace = harness.workspace.to_string_lossy().into_owned();
    let env = &harness.seen_env.borrow()[at];
    assert!(
        env.contains(&("BUILD_WORKSPACE_DIRECTORY".to_owned(), workspace)),
        "{env:?}"
    );
}
fn two_sets(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    let mut module = Vec::new();
    for (ecosystem, dir, set, manifest) in [
        ("composer", "php", "web", "{}"),
        ("pub", "dart", "app", "name: app\n"),
    ] {
        let hub = dx_families::hub(ecosystem).expect("setup.hubs entry");
        module.push(format!(
            "{e} = use_extension(\"{x}\", \"{e}\")\n{e}.{tag}(name = \"{set}\", lock = \"//{dir}:{lock}\")\n",
            e = hub.ecosystem,
            x = hub.extension,
            tag = hub.tag.as_deref().expect("tag"),
            lock = hub.lock.as_deref().expect("lock"),
        ));
        harness.write_source(&format!("{dir}/{}", hub.manifest), manifest);
    }
    harness.write_source("MODULE.bazel", &module.concat());
    harness.write_source("BUILD.bazel", "");
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.generate_code = Some(0i32);
    harness
}

fn two_resolvers() -> [&'static str; 2] {
    let mut resolvers = ["composer", "pub"].map(|ecosystem| {
        dx_families::hub(ecosystem)
            .and_then(|hub| hub.resolver.as_deref())
            .expect("resolver")
    });
    resolvers.sort_unstable();
    resolvers
}

#[test]
fn apply_builds_every_resolver_in_one_bazel_build() {
    let harness = two_sets("apply-lock-one-build");
    let resolvers = two_resolvers();
    script_launchers(&harness, &resolvers);
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    let builds = harness.build_argv.borrow();
    let resolver_builds: Vec<&Vec<String>> = builds
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == "build"))
        .filter(|argv| {
            resolvers
                .iter()
                .any(|resolver| argv.iter().any(|arg| arg == resolver))
        })
        .collect();
    assert_eq!(resolver_builds.len(), 1, "{builds:?}\n{out}{err}");
    assert!(
        resolver_builds[0].ends_with(&resolvers.map(str::to_owned)),
        "{builds:?}"
    );
    for resolver in resolvers {
        let launcher = launcher_of(resolver);
        let runs = builds
            .iter()
            .filter(|argv| argv.first() == Some(&launcher))
            .count();
        assert_eq!(runs, 1, "{builds:?}");
    }
    let queries = harness.query.calls.borrow();
    let probes: Vec<_> = queries
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == "cquery"))
        .collect();
    assert_eq!(probes.len(), 1, "{queries:?}");
    assert_eq!(probes[0].last(), Some(&resolvers.join(" + ")));
}

#[test]
fn a_failed_batch_build_names_the_resolver_that_did_not_build() {
    let resolvers = two_resolvers();
    let [built, broken] = resolvers;
    let all_built = two_sets("apply-lock-batch-built");
    drop(all_built.run(&["generate", "--apply"]));
    let batch = all_built
        .build_argv
        .borrow()
        .iter()
        .position(|argv| argv.ends_with(&resolvers.map(str::to_owned)))
        .expect("batch build");
    let mut harness = two_sets("apply-lock-batch-unbuilt");
    harness.launch_codes = [vec![0i32; batch], vec![1i32, 0i32, 1i32, 0i32]].concat();
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains(&format!("{broken} did not build: bazel exited 1")),
        "{err}"
    );
    assert!(!err.contains(&format!("{built} did not build")), "{err}");
    let builds = harness.build_argv.borrow();
    assert!(
        builds
            .iter()
            .any(|argv| argv.last().map(String::as_str) == Some(built))
    );
}

#[test]
fn generate_skips_a_lock_set_outside_the_scope() {
    let (mut harness, hub) = composer_set("generate-lock-scoped");
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.write_source("web/BUILD.bazel", "");
    harness.write_source("php/BUILD.bazel", "");
    let resolver = hub.resolver.as_deref().expect("resolver");
    let (_, out, err) = harness.run(&["generate", "--apply", "//web:all"]);
    assert!(resolver_runs(&harness, resolver).is_empty(), "{out}{err}");
    let (_, out_5, err_7) = harness.run(&["generate", "--apply", "//php:all"]);
    assert_eq!(resolver_runs(&harness, resolver).len(), 1, "{out_5}{err_7}");
}
#[test]
fn generate_apply_runs_the_resolver_without_check() {
    let (mut harness, hub) = composer_set("generate-lock-apply");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    let runs = resolver_runs(&harness, hub.resolver.as_deref().expect("resolver"));
    assert_eq!(runs.len(), 1, "{out}{err}");
    assert!(!runs[0].iter().any(|arg| arg == "--check"), "{runs:?}");
}

#[test]
fn a_resolver_that_breaks_fails_the_apply() {
    let (mut harness, _) = composer_set("generate-lock-broken");
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.app_code = Some(2i32);
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("lock of web not written:"), "{err}");
    assert!(err.contains("exited 2"), "{err}");
}
#[test]
fn a_resolver_that_does_not_build_fails_the_apply() {
    let (mut harness, hub) = composer_set("generate-lock-unbuilt");
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.bazel_code = 1i32;
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    let resolver = hub.resolver.as_deref().expect("resolver");
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains(&format!(
            "lock of web not written: {resolver} did not build: bazel exited 1"
        )),
        "{err}"
    );
    assert!(resolver_runs(&harness, resolver).is_empty(), "{err}");
}
#[test]
fn generate_check_says_which_lock_it_would_create() {
    let harness = cargo_workspace("generate-seed-check", "check");
    let (code, out, err) = harness.run(&["generate"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains(&format!(
            "dx: would create {}; run dx generate --apply",
            Ecosystem::Cargo.lockfile()
        )),
        "{err}"
    );
    assert!(!harness.workspace.join(Ecosystem::Cargo.lockfile()).exists());
    let (code_8, out_4, _) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code_8, 1i32, "{out_4}");
    let events = Stream::of(&out_4);
    let pending = events.with_code("wiring_pending");
    assert!(
        pending["message"]
            .as_str()
            .is_some_and(|message| message
                .contains(&format!("would create {}", Ecosystem::Cargo.lockfile()))),
        "{out_4}"
    );
    assert!(
        !harness
            .build_argv
            .borrow()
            .iter()
            .any(|argv| argv.contains(&backend::cargo_label("rules_dx")))
    );
}

#[test]
fn generate_seeds_a_build_file_for_each_new_cargo_member() {
    for (mode, apply) in [("check", false), ("default", true)] {
        let mut harness = Harness::new(&format!("generate-seed-member-build-{mode}"));
        harness.write_source(
            "MODULE.bazel",
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\nuse_repo(crate, \"crates\")\n",
        );
        harness.write_source("BUILD.bazel", "");
        harness.write_source(
            "Cargo.toml",
            "[workspace]\nmembers = [\"new\", \"built\", \"virtual\"]\n",
        );
        harness.write_source("Cargo.lock", "version = 4\n");
        harness.write_source("new/Cargo.toml", "[package]\nname = \"new\"\n");
        harness.write_source("built/Cargo.toml", "[package]\nname = \"built\"\n");
        harness.write_source("built/BUILD", "");
        harness.write_source("virtual/Cargo.toml", "[workspace]\n");
        harness.intended = Some(intended_witness(mode, true, "", ""));
        let mut args = vec!["generate"];
        if apply {
            args.push("--apply");
        }
        let (_, out, err) = harness.run(&args);
        let note = if apply {
            "dx: wrote new/BUILD.bazel"
        } else {
            "dx: would create new/BUILD.bazel; run dx generate --apply"
        };
        assert!(err.contains(note), "{mode}: {out}{err}");
        assert_eq!(
            harness.workspace.join("new/BUILD.bazel").exists(),
            apply,
            "{mode}"
        );
        assert!(!err.contains("built/BUILD.bazel"), "{mode}: {err}");
        assert!(!err.contains("virtual/BUILD.bazel"), "{mode}: {err}");
    }
}

#[test]
fn generate_leaves_a_full_cargo_lock_alone_and_asks_for_a_root_build() {
    let mut harness = Harness::new("generate-seed-full");
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source(manifest_of(Ecosystem::Cargo), "[package]\nname = \"app\"\n");
    harness.write_source(Ecosystem::Cargo.lockfile(), "version = 4\n");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(err.contains("run dx init --apply"), "{err}");
    assert!(
        !err.contains(&format!("{} not written", Ecosystem::Cargo.lockfile())),
        "{err}"
    );
    let lock =
        fs::read_to_string(harness.workspace.join(Ecosystem::Cargo.lockfile())).expect("read");
    assert_eq!(lock, "version = 4\n");
}

#[test]
fn generate_reports_a_uv_lock_it_cannot_create() {
    let mut harness = Harness::new("generate-seed-uv");
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source(manifest_of(Ecosystem::Uv), "[project]\nname = \"app\"\n");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains(&format!("dx: {} not created:", Ecosystem::Uv.lockfile())),
        "{err}"
    );
    assert!(!harness.workspace.join(Ecosystem::Uv.lockfile()).exists());
}
