use super::*;
use dx_plan::plan::PROBE_EXPR;
use dx_update::backend::UV_VERSION_LINE;

fn cargo_workspace(name: &str, mode: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    harness.write_source(manifest_of(Ecosystem::Cargo), "[package]\nname = \"app\"\n");
    harness.intended = Some(intended_witness(mode, true, "", ""));
    harness
}

fn bazel(verb: &str, options: &[&str], tail: &[&str]) -> Vec<String> {
    [
        &[
            "bazel",
            "--nohome_rc",
            "--nosystem_rc",
            verb,
            "--config=dx_build_dev",
        ],
        options,
        &[
            "--track_incremental_state",
            "--keep_state_after_build",
            "--nodiscard_analysis_cache",
            "--@rules_dx//config:clippy_output_diagnostics=true",
            "--@rules_dx//config:rustc_output_diagnostics=true",
        ],
        tail,
    ]
    .concat()
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn untimed_notes(err: &str) -> Vec<&str> {
    dx_notes(err)
        .into_iter()
        .filter(|note| !note.starts_with("phase "))
        .collect()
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
    assert_eq!(
        builds[run],
        bazel(
            "run",
            &[],
            &[
                &backend::cargo_label("rules_dx"),
                "--",
                "generate-lockfile",
                "--manifest-path",
                &manifest
            ]
        )
    );
    assert_eq!(
        harness.seen_env.borrow()[run],
        Vec::<(String, String)>::new()
    );
    assert_eq!(
        dx_notes(&err),
        [
            "wrote MODULE.bazel".to_owned(),
            format!(
                "{} is still empty after cargo generate-lockfile; run dx generate --apply again",
                Ecosystem::Cargo.lockfile()
            )
        ]
    );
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
    assert_eq!(
        *run,
        bazel(
            "run",
            &[],
            &[
                resolver,
                "--",
                "--dir",
                &harness.workspace.to_string_lossy()
            ]
        )
    );
    assert_eq!(
        dx_notes(&err),
        [format!(
            "{} is still empty after maven; run dx generate --apply again",
            hub.lock.as_deref().expect("lock")
        )]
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
    assert_eq!(
        (code, untimed_notes(&err)),
        (
            1i32,
            vec![
                "incomplete_results: no test.xml artifacts were reported",
                "phases: generate clean, format clean, lint clean, typecheck clean, test failed"
            ]
        )
    );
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
#[test]
fn lock_resolvers_carry_the_bazel_options_after_the_double_dash() {
    let options = ["--config=ci", "--jobs=3"];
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
        let runs = resolver_runs(&harness, resolver);
        let queries = harness.query.calls.borrow();
        let cqueries: Vec<Vec<String>> = queries
            .iter()
            .filter(|argv| argv.last().map(String::as_str) == Some(resolver))
            .cloned()
            .collect();
        let dir = harness.workspace.join("php").to_string_lossy().into_owned();
        assert_eq!(
            (builds, runs, cqueries),
            (
                vec![bazel("build", &options, &[resolver])],
                vec![bazel("run", &options, &[resolver, "--", "--dir", &dir])],
                vec![bazel(
                    "cquery",
                    &options,
                    &["--keep_going", "--output=starlark", PROBE_EXPR, resolver]
                )]
            ),
            "{words:?}\n{out}{err}"
        );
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
    assert_eq!(
        dx_notes(&err),
        [format!(
            "{} not created: {resolver} is incompatible with this platform",
            hub.lock.as_deref().expect("lock")
        )]
    );
}

#[test]
fn a_crashed_lock_tools_probe_fails_the_apply() {
    for code in [33i32, 37i32] {
        let (mut harness, hub) = composer_set(&format!("check-lock-probe-{code}"));
        harness.intended = Some(intended_witness("default", true, "", ""));
        let resolver = hub.resolver.as_deref().expect("resolver");
        harness
            .query
            .script_failure(code, "FATAL: bazel ran out of memory and crashed\n");
        let (exit, out, err) = harness.run(&["check", "--apply"]);
        assert_ne!(exit, 0i32, "probe exit {code}\n{out}{err}");
        assert_eq!(
            untimed_notes(&err),
            [
                format!(
                    "lock of web not written: {resolver} has no probe answer: bazel cquery exited {code}"
                ),
                "phases: generate findings, format clean, lint clean, typecheck clean".to_owned()
            ]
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
    assert_eq!(dx_notes(&err), Vec::<&str>::new(), "{out}");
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
    assert_eq!(
        *env,
        [
            ("BUILD_WORKSPACE_DIRECTORY".to_owned(), workspace.clone()),
            ("BUILD_WORKING_DIRECTORY".to_owned(), workspace)
        ]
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
    assert_eq!(*resolver_builds[0], bazel("build", &[], &resolvers));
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
    assert_eq!(
        dx_notes(&err),
        [format!(
            "lock of web not written: {broken} did not build: bazel exited 1"
        )]
    );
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
    let (mut harness, hub) = composer_set("generate-lock-broken");
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.app_code = Some(2i32);
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        dx_notes(&err),
        [format!(
            "lock of web not written: {} exited 2",
            hub.resolver.as_deref().expect("resolver")
        )]
    );
}
#[test]
fn a_resolver_that_does_not_build_fails_the_apply() {
    let (mut harness, hub) = composer_set("generate-lock-unbuilt");
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.bazel_code = 1i32;
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    let resolver = hub.resolver.as_deref().expect("resolver");
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        dx_notes(&err),
        [format!(
            "lock of web not written: {resolver} did not build: bazel exited 1"
        )]
    );
    assert!(resolver_runs(&harness, resolver).is_empty(), "{err}");
}
#[test]
fn generate_check_says_which_lock_it_would_create() {
    let harness = cargo_workspace("generate-seed-check", "check");
    let (code, out, err) = harness.run(&["generate"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        dx_notes(&err),
        [format!(
            "would create {}; run dx generate --apply",
            Ecosystem::Cargo.lockfile()
        )]
    );
    assert!(!harness.workspace.join(Ecosystem::Cargo.lockfile()).exists());
    let (code_8, out_4, _) = harness.run(&["generate", "--output=json"]);
    assert_eq!(code_8, 1i32, "{out_4}");
    let events = Stream::of(&out_4);
    let pending = events.with_code("wiring_pending");
    assert_eq!(
        pending["message"],
        format!(
            "would create {}; run dx generate --apply",
            Ecosystem::Cargo.lockfile()
        ),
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
    let mut actual = Vec::new();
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
        let (_, _, err) = harness.run(&args);
        let notes: Vec<String> = dx_notes(&err).into_iter().map(str::to_owned).collect();
        actual.push((
            mode,
            notes,
            harness.workspace.join("new/BUILD.bazel").exists(),
        ));
    }
    let expected: Vec<(&str, Vec<String>, bool)> = vec![
        (
            "check",
            vec!["would create new/BUILD.bazel; run dx generate --apply".to_owned()],
            false,
        ),
        ("default", vec!["wrote new/BUILD.bazel".to_owned()], true),
    ];
    assert_eq!(actual, expected);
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
    assert_eq!(
        dx_notes(&err),
        [
            "the lock labels need a root BUILD.bazel; run dx init --apply",
            "wrote MODULE.bazel"
        ]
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
    assert_eq!(
        dx_notes(&err),
        [format!(
            "{lock} not created: backend_unavailable: cannot run uv for {lock}: set DX_UV_BIN to the absolute path of the pinned {UV_VERSION_LINE} from @dx_tools//:uv; PATH is never searched; Bazel resolution failed: cquery for @dx_tools//:uv failed: could not run bazel: unscripted query",
            lock = Ecosystem::Uv.lockfile()
        )]
    );
    assert!(!harness.workspace.join(Ecosystem::Uv.lockfile()).exists());
}
