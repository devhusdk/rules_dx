use super::*;
use crate::wiring::{check_pnpm_lock, check_uv_lock, seed_uv_lock};
use dx_output::ColorMode;
use dx_plan::args::{CommonOptions, OperationMode};
use dx_update::backend::{UV_VERSION_LINE, UvClosure};

const CARGO_LABEL: &str = "@rules_dx//rust:cargo";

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
        .position(|argv| argv.iter().any(|arg| arg == CARGO_LABEL))
        .expect("cargo run");
    let manifest = harness
        .workspace
        .join(manifest_of(Ecosystem::Cargo))
        .display()
        .to_string();
    assert_eq!(
        builds[run],
        bazel_argv(
            "run",
            &[],
            &[
                CARGO_LABEL,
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
        bazel_argv(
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

#[test]
fn a_resolver_warning_reaches_the_terminal_and_json_without_failing_the_lock() {
    let hub = dx_families::hub("maven").expect("setup.hubs entry maven");
    for (mode, args) in [
        ("plain", ["generate", "--apply"].as_slice()),
        ("json", ["generate", "--apply", "--output=json"].as_slice()),
    ] {
        let mut harness = Harness::new(&format!("generate-lock-warning-{mode}"));
        harness.write_source(&hub.manifest, "");
        harness.write_source("BUILD.bazel", "");
        harness.intended = Some(intended_witness("default", true, "", ""));
        harness.lock_warnings = Some("first package\nsecond package\n".to_owned());
        let (_, out, err) = harness.run(args);
        let shown = if mode == "json" { &out } else { &err };
        for warning in ["first package", "second package"] {
            assert!(shown.contains(warning), "{out}{err}");
        }
    }
}

#[test]
fn a_flutter_project_gets_its_first_lock_from_the_flutter_sdk() {
    let mut harness = Harness::new("generate-flutter-lock");
    let hub = dx_families::hub("pub").expect("setup.hubs entry pub");
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    harness.write_source(
        &hub.manifest,
        "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n",
    );
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    let tool = dx_families::command("flutter", "pub").expect("command");
    let builds = harness.build_argv.borrow();
    let runs: Vec<&Vec<String>> = builds
        .iter()
        .filter(|argv| argv.iter().any(|arg| arg == tool))
        .collect();
    assert_eq!(
        runs,
        [&bazel_argv(
            "run",
            &[],
            &[
                tool,
                "--",
                "get",
                "--directory",
                &harness.workspace.to_string_lossy()
            ]
        )],
        "{out}{err}"
    );
    let resolver = hub.resolver.as_deref().expect("resolver");
    assert!(harness.resolver_runs(resolver).is_empty(), "{out}{err}");
}

fn state_generate(
    name: &str,
    ecosystem: &str,
    command: (&str, &str),
    files: &[(&str, &str)],
    app_code: i32,
) -> (Vec<Vec<String>>, String) {
    let mut harness = Harness::new(name);
    let hub = dx_families::hub(ecosystem).expect("setup.hubs entry");
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    for (path, contents) in files {
        harness.write_source(path, contents);
    }
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.app_code = Some(app_code);
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    let resolver = hub.resolver.as_deref().expect("resolver");
    let tool = dx_families::command(command.0, command.1).expect("command");
    let runs = harness
        .build_argv
        .borrow()
        .iter()
        .filter_map(|argv| {
            let start = argv.iter().position(|arg| arg == tool || arg == resolver)?;
            argv.iter()
                .any(|arg| arg == "--")
                .then(|| argv[start..].to_vec())
        })
        .map(|argv| {
            argv.into_iter()
                .map(|arg| arg.replace(&*harness.workspace.to_string_lossy(), "."))
                .collect()
        })
        .collect();
    (runs, format!("{out}{err}"))
}

#[test]
fn a_swift_project_gets_its_first_versions_from_swift_package() {
    let resolve = [
        "@rules_dx//swift/private/tools:swift",
        "--",
        "package",
        "resolve",
    ]
    .map(str::to_owned)
    .to_vec();
    let lock = ["@rules_dx//swift/private/tools/lock", "--", "--dir", "."]
        .map(str::to_owned)
        .to_vec();
    let swift = |name, code| {
        state_generate(
            name,
            "swiftpm",
            ("swift", "swift"),
            &[("Package.swift", "")],
            code,
        )
    };
    let (runs, shown) = swift("generate-swift-lock", 0i32);
    assert_eq!(runs, [resolve.clone(), lock], "{shown}");
    let (failed, notes) = swift("generate-swift-lock-fails", 1i32);
    assert_eq!(failed, [resolve], "{notes}");
    assert!(
        notes.contains("swiftpm.lock.json not written: swift package resolve exited 1"),
        "{notes}"
    );
}

#[test]
fn a_perl_lock_is_written_from_a_snapshot_carton_has_just_resolved() {
    let install = ["@rules_dx//perl/private/tools:carton", "--", "install"]
        .map(str::to_owned)
        .to_vec();
    let lock = ["@rules_dx//perl/private/tools/lock", "--", "--dir", "."]
        .map(str::to_owned)
        .to_vec();
    let perl = |name, files: &[(&str, &str)], code| {
        state_generate(name, "cpan", ("perl", "carton"), files, code)
    };
    let manifest = ("cpanfile", "requires 'Mojolicious';\n");
    let (runs, shown) = perl("generate-cpan-lock", &[manifest], 0i32);
    assert_eq!(runs, [install.clone(), lock.clone()], "{shown}");
    let snapshot = (
        "cpanfile.snapshot",
        "# carton snapshot format: version 1.0\n",
    );
    let (kept, seen) = perl("generate-cpan-lock-kept", &[manifest, snapshot], 0i32);
    assert_eq!(kept, [install.clone(), lock], "{seen}");
    let (failed, notes) = perl("generate-cpan-lock-fails", &[manifest], 1i32);
    assert_eq!(failed, [install], "{notes}");
    assert!(
        notes.contains("cpan.lock.json not written: carton install exited 1"),
        "{notes}"
    );
}

#[test]
fn a_perl_lock_tool_that_refuses_a_stale_lock_has_carton_resolve_first() {
    let files = [
        ("cpanfile", "requires 'Path::Tiny';\n"),
        (
            "cpanfile.snapshot",
            "# carton snapshot format: version 1.0\n",
        ),
        ("cpan.lock.json", "{}\n"),
    ];
    let (runs, shown) = state_generate(
        "generate-cpan-lock-stale",
        "cpan",
        ("perl", "carton"),
        &files,
        1i32,
    );
    let commands: Vec<&str> = runs.iter().map(|run| run[0].as_str()).collect();
    assert_eq!(
        commands,
        [
            "@rules_dx//perl/private/tools/lock",
            "@rules_dx//perl/private/tools:carton"
        ],
        "{shown}"
    );
    assert!(
        shown.contains("lock of cpan not written: carton install exited 1"),
        "{shown}"
    );
}

fn mix_project(name: &str, mode: &str) -> (Harness, &'static dx_families::Hub) {
    let mut harness = Harness::new(name);
    let hub = dx_families::hub("hex").expect("setup.hubs entry hex");
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    harness.write_source(&hub.manifest, "");
    harness.write_source(hub.state.as_deref().expect("state"), "%{}\n");
    harness.intended = Some(intended_witness(mode, true, "", ""));
    (harness, hub)
}

#[test]
fn a_mix_project_gets_its_first_lock_only_with_apply() {
    let (check, hub) = mix_project("generate-mix-check", "check");
    let lock = hub.lock.as_deref().expect("lock");
    let resolver = hub.resolver.as_deref().expect("resolver");
    let (code, out, err) = check.run(&["generate"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        dx_notes(&err),
        [format!("would create {lock}; run dx generate --apply")]
    );
    assert_eq!(
        check.resolver_runs(resolver),
        Vec::<Vec<String>>::new(),
        "{err}"
    );
    let (apply, _) = mix_project("generate-mix-apply", "default");
    let (_, applied, notes) = apply.run(&["generate", "--apply"]);
    assert_eq!(
        apply.resolver_runs(resolver),
        [bazel_argv(
            "run",
            &[],
            &[resolver, "--", "--dir", &apply.workspace.to_string_lossy()]
        )],
        "{applied}{notes}"
    );
}

#[test]
fn a_mix_lock_with_a_git_entry_gets_a_note_and_no_failure() {
    for (mode, args) in [
        ("check", ["generate"].as_slice()),
        ("default", ["generate", "--apply"].as_slice()),
    ] {
        let (mut harness, hub) = mix_project(&format!("generate-mix-git-{mode}"), mode);
        harness.generate_code = Some(0i32);
        let state = hub.state.as_deref().expect("state");
        harness.write_source(
            state,
            "%{\"own\": {:git, \"https://git.example/own.git\", \"abc\", []}}\n",
        );
        let (code, out, err) = harness.run(args);
        assert_eq!(code, 0i32, "{out}{err}");
        let lock = hub.lock.as_deref().expect("lock");
        assert_eq!(
            dx_notes(&err),
            [format!(
                "{lock} not created: {state}: entry own is not from https://github.com/, and dx locks git packages only from there"
            )]
        );
        let resolver = hub.resolver.as_deref().expect("resolver");
        assert_eq!(harness.resolver_runs(resolver), Vec::<Vec<String>>::new());
    }
}

#[test]
fn a_failed_first_mix_lock_leaves_no_lock_and_no_hub() {
    let (mut harness, hub) = mix_project("generate-mix-broken", "default");
    harness.generate_code = Some(0i32);
    harness.app_code = Some(2i32);
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let lock = hub.lock.as_deref().expect("lock");
    assert_eq!(
        dx_notes(&err),
        [format!(
            "{lock} not written: hex exited 2; run dx generate --apply again"
        )]
    );
    assert!(!harness.workspace.join(lock).exists());
    assert_eq!(module_of(&harness).calls_named("use_extension").count(), 0);
}

#[test]
fn generate_apply_runs_the_maven_resolver_for_a_wired_lock() {
    let mut harness = Harness::new("generate-maven-wired");
    let hub = dx_families::hub("maven").expect("setup.hubs entry maven");
    let lock = hub.lock.as_deref().expect("lock");
    harness.write_source(&hub.manifest, "[libraries]\n");
    harness.write_source(lock, "{}\n");
    harness.write_source("BUILD.bazel", "");
    harness.write_source(
        "MODULE.bazel",
        &format!(
            "maven = use_extension(\"{}\", \"maven\")\nmaven.from_toml(name = \"{hub}\", libs_versions_toml = \"//:{}\")\nmaven.install(name = \"{hub}\", lock_file = \"//:{lock}\")\nuse_repo(maven, \"{hub}\")\n",
            hub.extension,
            hub.manifest,
            hub = hub.hub,
        ),
    );
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    let resolver = hub.resolver.as_deref().expect("resolver");
    assert_eq!(harness.resolver_runs(resolver).len(), 1, "{out}{err}");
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

const PREPARING: &str = "preparing the lock tools with Bazel";

fn lock_notes(err: &str) -> Vec<&str> {
    let mut notes = dx_notes(err);
    notes.retain(|note| *note != PREPARING);
    notes
}

fn launcher_of(resolver: &str) -> String {
    dx_tool_resolve::join_under("/exec/root", &launcher_path(resolver))
        .to_string_lossy()
        .into_owned()
}

#[test]
fn apply_runs_the_built_launcher_without_bazel_run() {
    let (mut harness, hub) = Harness::composer_lock("apply-lock-launcher");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let resolver = hub.resolver.as_deref().expect("resolver");
    script_launchers(&harness, &[resolver]);
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(dx_notes(&err), [PREPARING], "{out}");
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
        harness.resolver_runs(resolver).is_empty(),
        "the resolver does not run"
    );
    let workspace = harness.workspace.to_string_lossy().into_owned();
    let env = &harness.seen_env.borrow()[at];
    let set: Vec<(&str, &str)> = env
        .iter()
        .filter(|(key, _)| key != dx_lock::WARNINGS_ENV)
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        set,
        [
            ("BUILD_WORKSPACE_DIRECTORY", workspace.as_str()),
            ("BUILD_WORKING_DIRECTORY", workspace.as_str())
        ]
    );
}

fn composer_beside_cargo(name: &str, cargo_hub: &str) -> (Harness, &'static str) {
    let (mut harness, hub) = Harness::composer_lock(name);
    harness.intended = Some(intended_witness("default", true, "", ""));
    let composer =
        fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("MODULE.bazel");
    harness.write_source(
        "MODULE.bazel",
        &format!(
            "{composer}crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"{cargo_hub}\", cargo_lock = \"//rs:Cargo.lock\", cargo_toml = \"//rs:Cargo.toml\")\nuse_repo(crate, \"{cargo_hub}\")\n"
        ),
    );
    harness.write_source("rs/Cargo.lock", "version = 4\n");
    (harness, hub.resolver.as_deref().expect("resolver"))
}

#[test]
fn apply_reports_a_broken_cargo_manifest_once_and_does_the_other_steps() {
    let workspace = "[workspace]\nmembers = [\"a\", \"b\"]\n";
    let package = "[package]\nname = \"a\"\n";
    for (name, root, member, blamed, wrote) in [
        ("root", "[workspace\n", package, "rs/Cargo.toml", Vec::new()),
        (
            "member",
            workspace,
            "[package\n",
            "rs/a/Cargo.toml",
            vec!["wrote rs/BUILD.bazel", "wrote rs/b/BUILD.bazel"],
        ),
    ] {
        let (harness, resolver) =
            composer_beside_cargo(&format!("apply-broken-cargo-{name}"), "crates");
        for (rel, text) in [
            ("rs/Cargo.toml", root),
            ("rs/a/Cargo.toml", member),
            ("rs/b/Cargo.toml", "[package]\nname = \"b\"\n"),
        ] {
            harness.write_source(rel, text);
        }
        let (code, out, err) = harness.run(&["generate", "--apply"]);
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        let (blaming, others): (Vec<_>, Vec<_>) = lock_notes(&err)
            .into_iter()
            .partition(|note| note.contains(blamed));
        assert_eq!(blaming.len(), 1, "{name}: {err}");
        assert!(
            blaming[0].contains("run dx generate --apply again"),
            "{name}: {err}"
        );
        assert_eq!(others, wrote, "{name}: {err}");
        assert_eq!(
            harness.resolver_runs(resolver).len(),
            1,
            "{name}: {out}{err}"
        );
    }
}

#[test]
fn apply_runs_cargo_for_the_root_lock_unless_its_own_workspace_is_unread() {
    let tools = "module(name = \"app\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"tool_crates\", cargo_lock = \"//tools:Cargo.lock\", cargo_toml = \"//tools:Cargo.toml\")\nuse_repo(crate, \"tool_crates\")\n";
    for (name, sources, blamed, cargo_runs) in [
        (
            "missing-lock",
            vec![("Cargo.toml", "[package\n")],
            "Cargo.toml",
            0usize,
        ),
        (
            "empty-lock",
            vec![("Cargo.toml", "[package\n"), ("Cargo.lock", "")],
            "Cargo.toml",
            0usize,
        ),
        (
            "member",
            vec![
                ("Cargo.toml", "[workspace]\nmembers = [\"a\"]\n"),
                ("a/Cargo.toml", "[package\n"),
            ],
            "a/Cargo.toml",
            0usize,
        ),
        (
            "other-workspace",
            vec![
                ("MODULE.bazel", tools),
                ("tools/Cargo.toml", "[package\n"),
                ("tools/Cargo.lock", "version = 4\n"),
            ],
            "tools/Cargo.toml",
            1usize,
        ),
    ] {
        let harness = cargo_workspace(&format!("apply-unread-cargo-{name}"), "default");
        for (rel, text) in sources {
            harness.write_source(rel, text);
        }
        let (code, out, err) = harness.run(&["generate", "--apply"]);
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        let naming = |part: &str| {
            dx_notes(&err)
                .iter()
                .filter(|note| note.contains(part))
                .count()
        };
        assert_eq!(naming(blamed), 1, "{name}: {err}");
        assert_eq!(naming("Cargo.lock"), cargo_runs, "{name}: {err}");
        let runs = harness
            .build_argv
            .borrow()
            .iter()
            .filter(|argv| argv.iter().any(|arg| arg == "generate-lockfile"))
            .count();
        assert_eq!(runs, cargo_runs, "{name}: {out}{err}");
    }
}

#[test]
fn apply_reports_a_broken_package_json_beside_a_wired_lock_once() {
    for (name, settings) in [("no-settings", None), ("settings", Some("packages: []\n"))] {
        let mut harness = Harness::new(&format!("apply-broken-package-json-{name}"));
        harness.intended = Some(intended_witness("default", true, "", ""));
        for (rel, text) in [
            (
                "MODULE.bazel",
                "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:pnpm-lock.yaml\")\nuse_repo(npm, \"npm\")\n",
            ),
            ("BUILD.bazel", ""),
            ("package.json", "{"),
            ("pnpm-lock.yaml", ""),
        ]
        .into_iter()
        .chain(settings.map(|text| ("pnpm-workspace.yaml", text)))
        {
            harness.write_source(rel, text);
        }
        let (code, out, err) = harness.run(&["generate", "--apply"]);
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        let blaming = dx_notes(&err)
            .into_iter()
            .filter(|note| note.contains("package.json"))
            .count();
        assert_eq!(blaming, 1, "{name}: {err}");
    }
}

#[cfg(unix)]
#[test]
fn apply_writes_pnpm_settings_through_a_symlinked_workspace_file() {
    let mut harness = Harness::new("apply-linked-pnpm-settings");
    harness.intended = Some(intended_witness("default", true, "", ""));
    for (rel, text) in [
        (
            "MODULE.bazel",
            "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:pnpm-lock.yaml\")\nuse_repo(npm, \"npm\")\n",
        ),
        ("BUILD.bazel", ""),
        ("package.json", "{}"),
        ("pnpm-lock.yaml", ""),
        ("shared/pnpm-workspace.yaml", "packages: []\n"),
    ] {
        harness.write_source(rel, text);
    }
    let link = harness.workspace.join("pnpm-workspace.yaml");
    std::os::unix::fs::symlink("shared/pnpm-workspace.yaml", &link).expect("link");
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    assert!(link.is_symlink());
    assert!(
        fs::read_to_string(harness.workspace.join("shared/pnpm-workspace.yaml"))
            .expect("shared")
            .contains("allowBuilds"),
        "{out}{err}"
    );
}

#[test]
fn apply_reports_unusable_dependency_sets_once() {
    let (harness, resolver) = composer_beside_cargo("apply-unusable-sets", "web");
    harness.write_source("rs/Cargo.toml", "[package]\nname = \"a\"\n");
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let notes = dx_notes(&err);
    assert_eq!(notes.len(), 1, "{err}");
    assert!(notes[0].contains("duplicate"), "{err}");
    assert!(harness.resolver_runs(resolver).is_empty(), "{out}{err}");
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
            e = hub.extension_name(),
            x = hub.extension,
            tag = hub.tag.as_deref().expect("tag"),
            lock = hub.lock.as_deref().expect("lock"),
        ));
        harness.write_source(&format!("{dir}/{}", hub.manifest), manifest);
        harness.write_source(&format!("{dir}/BUILD.bazel"), "");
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
fn a_pubspec_it_cannot_read_is_reported_once_beside_the_other_locks() {
    let [composer, dart] = ["composer", "pub"].map(|ecosystem| {
        dx_families::hub(ecosystem)
            .and_then(|hub| hub.resolver.as_deref())
            .expect("resolver")
    });
    for (name, apply, at_root, incompatible) in [
        ("apply", true, false, false),
        ("apply-root", true, true, false),
        ("apply-root-incompatible", true, true, true),
        ("check", false, false, false),
        ("check-root", false, true, false),
    ] {
        let (words, mode): (&[&str], &str) = if apply {
            (&["generate", "--apply"], "default")
        } else {
            (&["generate"], "check")
        };
        let mut harness = two_sets(&format!("unread-pubspec-{name}"));
        harness.intended = Some(intended_witness(mode, true, "", ""));
        let pubspec = if at_root {
            let module =
                fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("MODULE.bazel");
            harness.write_source("MODULE.bazel", &module.replace("\"//dart:", "\"//:"));
            "pubspec.yaml"
        } else {
            "dart/pubspec.yaml"
        };
        fs::write(harness.workspace.join(pubspec), b"\xff").expect("bytes");
        if incompatible {
            harness
                .query
                .script_stdout(&format!("@{dart}:lock incompatible\n"));
        }
        let (code, out, err) = harness.run(words);
        assert_eq!(code, 1i32, "{name}: {out}{err}");
        let blaming = dx_notes(&err)
            .into_iter()
            .filter(|note| note.contains("pubspec.yaml"))
            .count();
        assert_eq!(blaming, 1, "{name}: {err}");
        let runs = harness.resolver_runs(composer);
        assert_eq!(runs.len(), 1, "{name}: {out}{err}");
        assert_eq!(
            runs[0].iter().any(|arg| arg == "--check"),
            !apply,
            "{name}: {runs:?}"
        );
        assert!(harness.resolver_runs(dart).is_empty(), "{name}: {out}{err}");
        assert!(
            !harness
                .seen_env
                .borrow()
                .iter()
                .flatten()
                .any(|pair| pair.0 == GENERATE_ENV_DEPENDENCY_SETS),
            "{name}: the dependency set targets are left as they are"
        );
    }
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
    let built = [
        &[dx_process::DOWNLOAD_TOPLEVEL_FLAG, "--keep_going"],
        resolvers.as_slice(),
    ]
    .concat();
    assert_eq!(
        without_bep_file(resolver_builds[0]),
        bazel_argv("build", &[], &built)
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
    harness.launch_codes = [vec![0i32; batch], vec![1i32, 0i32]].concat();
    harness.raw_bep = Some(vec![
        serde_json::json!({
            "id": {"targetCompleted": {"label": built}},
            "completed": {"success": true},
        })
        .to_string(),
    ]);
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        lock_notes(&err),
        [format!(
            "lock of web not written: {broken} did not build: bazel exited 1"
        )]
    );
    assert_eq!(harness.resolver_runs(built).len(), 1, "{out}{err}");
    assert!(harness.resolver_runs(broken).is_empty(), "{out}{err}");
}

#[test]
fn generate_skips_a_lock_set_outside_the_scope() {
    let (mut harness, hub) = Harness::composer_lock("generate-lock-scoped");
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.write_source("web/BUILD.bazel", "");
    harness.write_source("php/BUILD.bazel", "");
    let resolver = hub.resolver.as_deref().expect("resolver");
    let (_, out, err) = harness.run(&["generate", "--apply", "//web:all"]);
    assert!(harness.resolver_runs(resolver).is_empty(), "{out}{err}");
    let (_, out_5, err_7) = harness.run(&["generate", "--apply", "//php:all"]);
    assert_eq!(harness.resolver_runs(resolver).len(), 1, "{out_5}{err_7}");
}

#[test]
fn generate_refreshes_a_terraform_lock_in_and_without_a_scope() {
    for (scope, runs) in [(&[][..], 1usize), (&["//php:all"], 1), (&["//web:all"], 0)] {
        let (mut harness, hub) = Harness::hub_lock("generate-lock-terraform", "terraform");
        harness.intended = Some(intended_witness("default", true, "", ""));
        harness.write_source("php/main.tf", "");
        harness.write_source("php/BUILD.bazel", "");
        harness.write_source("web/BUILD.bazel", "");
        let argv = [&["generate", "--apply"][..], scope].concat();
        let (_, out, err) = harness.run(&argv);
        let resolver = hub.resolver.as_deref().expect("resolver");
        assert_eq!(
            harness.resolver_runs(resolver).len(),
            runs,
            "{scope:?}: {out}{err}"
        );
    }
}

#[test]
fn generate_apply_runs_the_resolver_without_check() {
    let (mut harness, hub) = Harness::composer_lock("generate-lock-apply");
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    let runs = harness.resolver_runs(hub.resolver.as_deref().expect("resolver"));
    assert_eq!(runs.len(), 1, "{out}{err}");
    assert!(!runs[0].iter().any(|arg| arg == "--check"), "{runs:?}");
}

#[test]
fn a_check_fails_on_the_exit_code_of_the_lock_check() {
    for (name, app_code, code, notes) in [
        ("current", 0i32, 0i32, Vec::new()),
        (
            "stale",
            1i32,
            1i32,
            vec!["lock of web is stale; run dx generate --apply".to_owned()],
        ),
    ] {
        let (mut harness, hub) = Harness::composer_lock(&format!("generate-lock-check-{name}"));
        harness.intended = Some(intended_witness("check", true, "", ""));
        harness.app_code = Some(app_code);
        let (got, out, err) = harness.run(&["generate"]);
        assert_eq!(got, code, "{name}: {out}{err}");
        assert_eq!(dx_notes(&err), notes, "{name}: {err}");
        let runs = harness.resolver_runs(hub.resolver.as_deref().expect("resolver"));
        assert_eq!(runs.len(), 1, "{name}: {out}{err}");
        assert!(runs[0].iter().any(|arg| arg == "--check"), "{runs:?}");
    }
}

#[test]
fn a_resolver_that_breaks_fails_the_apply() {
    let (mut harness, hub) = Harness::composer_lock("generate-lock-broken");
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.app_code = Some(2i32);
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        lock_notes(&err),
        [format!(
            "lock of web not written: {} exited 2",
            hub.resolver.as_deref().expect("resolver")
        )]
    );
}
#[test]
fn a_resolver_that_does_not_build_fails_the_apply() {
    let (mut harness, hub) = Harness::composer_lock("generate-lock-unbuilt");
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness.bazel_code = 1i32;
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    let resolver = hub.resolver.as_deref().expect("resolver");
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        lock_notes(&err),
        [format!(
            "lock of web not written: {resolver} did not build: bazel exited 1"
        )]
    );
    assert!(harness.resolver_runs(resolver).is_empty(), "{err}");
}
#[test]
fn generate_check_says_which_lock_it_would_create() {
    let mut harness = cargo_workspace("generate-seed-check", "check");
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
            .any(|argv| argv.iter().any(|arg| arg == CARGO_LABEL))
    );
    harness.bazel_code = 2i32;
    let (failed, out_bazel, _) = harness.run(&["generate", "--output=json"]);
    assert_eq!(failed, 2i32, "{out_bazel}");
    assert_eq!(
        Stream::of(&out_bazel).with_code("wiring_pending")["message"],
        pending["message"],
        "{out_bazel}"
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
            "{lock} not created: backend_unavailable: cannot run uv for {lock}: set DX_UV_BIN to the absolute path of the pinned {UV_VERSION_LINE} of rules_dx; PATH is never searched; Bazel resolution failed: cquery for @rules_dx//core/quality/artifacts:uv failed: could not run bazel: unscripted query",
            lock = Ecosystem::Uv.lockfile()
        )]
    );
    assert!(!harness.workspace.join(Ecosystem::Uv.lockfile()).exists());
}

#[test]
fn the_first_uv_lock_resolves_through_the_proxy() {
    let harness = Harness::new("generate-seed-uv-proxy");
    let runner = harness.runner();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let pinned = |name: &str| Some(harness.workspace.join(name).display().to_string());
    let closure = UvClosure {
        uv: pinned("uv"),
        python: pinned("python"),
        ..UvClosure::default()
    };
    seed_uv_lock(
        &mut harness.env(&runner, &mut out, &mut err),
        &mut Wiring::default(),
        &closure,
        "",
        Ecosystem::Uv.lockfile(),
    );
    let seen = harness.seen_env.borrow();
    assert_eq!(seen.len(), 1, "{}", String::from_utf8_lossy(&err));
    assert!(seen[0].contains(&proxy()), "{seen:?}");
}

#[test]
fn generate_seeds_the_first_lock_of_a_folder_in_that_folder() {
    let manifest = "{\"packageManager\": \"pnpm@9.1.0\", \"dependencies\": {\"a\": \"1\"}}";
    for (name, settings, ignores_workspace) in [
        ("generate-seed-folder", None, false),
        (
            "generate-seed-folder-below-settings",
            Some("packages:\n  - .\n"),
            true,
        ),
    ] {
        let mut harness = Harness::new(name);
        harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
        harness.write_source("BUILD.bazel", "");
        harness.write_source(&format!("web/{}", manifest_of(Ecosystem::Npm)), manifest);
        if let Some(text) = settings {
            harness.write_source("pnpm-workspace.yaml", text);
        }
        harness.intended = Some(intended_witness("default", true, "", ""));
        let (code, out, err) = harness.run(&["generate", "--apply"]);
        assert_eq!(code, 1i32, "{out}{err}");
        let web = harness.workspace.join("web").display().to_string();
        let pnpm = backend::pnpm_label();
        let mut want = vec![
            pnpm.as_str(),
            "--",
            "--node_options=--use-system-ca",
            "--dir",
            web.as_str(),
        ];
        if ignores_workspace {
            want.push("--ignore-workspace");
        }
        want.extend(["install", "--lockfile-only"]);
        assert!(
            harness
                .build_argv
                .borrow()
                .contains(&bazel_argv("run", &[], &want)),
            "{:?}",
            harness.build_argv.borrow()
        );
        assert!(
            dx_notes(&err).iter().any(|note| *note
                == format!(
                    "web/{} is still empty after pnpm install; run dx generate --apply again",
                    Ecosystem::Npm.lockfile()
                )),
            "{err}"
        );
    }
}

#[test]
fn generate_seeds_the_cargo_lock_of_a_folder_in_that_folder() {
    let mut harness = Harness::new("generate-seed-cargo-folder");
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    let rel = format!("tools/{}", manifest_of(Ecosystem::Cargo));
    harness.write_source(
        &rel,
        "[package]\nname = \"tools\"\nversion = \"0.1.0\"\n[dependencies]\nserde = \"1\"\n",
    );
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let lock = format!("//tools:{}", Ecosystem::Cargo.lockfile());
    let module = module_of(&harness);
    assert!(
        module
            .cargo_hubs()
            .expect("cargo hubs")
            .iter()
            .any(|hub| hub.cargo_lock == Some(lock.as_str())),
        "{}",
        module.source()
    );
    let manifest = harness.workspace.join(&rel).display().to_string();
    assert!(
        harness.build_argv.borrow().contains(&bazel_argv(
            "run",
            &[],
            &[
                CARGO_LABEL,
                "--",
                "generate-lockfile",
                "--manifest-path",
                &manifest,
            ]
        )),
        "{:?}",
        harness.build_argv.borrow()
    );
    assert!(
        dx_notes(&err).iter().any(|note| *note
            == format!(
                "tools/{} is still empty after cargo generate-lockfile; run dx generate --apply again",
                Ecosystem::Cargo.lockfile()
            )),
        "{err}"
    );
}

#[test]
fn generate_writes_a_build_file_in_the_folder_whose_lock_it_wires() {
    let mut harness = Harness::new("generate-wired-folder-build");
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("BUILD.bazel", "");
    harness.write_source(
        &format!("examples/api/{}", manifest_of(Ecosystem::Uv)),
        "[project]\nname = \"api\"\nversion = \"1\"\n",
    );
    harness.write_source(
        &format!("examples/api/{}", Ecosystem::Uv.lockfile()),
        "version = 1\nrevision = 3\nrequires-python = \">=3.12\"\n\n[[package]]\nname = \"api\"\nversion = \"1\"\nsource = { virtual = \".\" }\n",
    );
    harness.intended = Some(intended_witness("default", true, "", ""));
    let (_, out, err) = harness.run(&["generate", "--apply"]);
    let module = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
    assert!(
        module.contains(&format!("//examples/api:{}", Ecosystem::Uv.lockfile())),
        "{module}{out}{err}"
    );
    assert!(
        dx_notes(&err).contains(&"wrote examples/api/BUILD.bazel"),
        "{err}"
    );
    assert!(harness.workspace.join("examples/api/BUILD.bazel").is_file());
}

#[test]
fn generate_without_apply_names_the_first_lock_of_each_folder() {
    let mut harness = Harness::new("generate-seed-folder-check");
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    for dir in ["one", "two"] {
        harness.write_source(
            &format!("{dir}/{}", manifest_of(Ecosystem::Uv)),
            "[project]\nname = \"app\"\n",
        );
    }
    harness.intended = Some(intended_witness("check", true, "", ""));
    let (code, out, err) = harness.run(&["generate"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let lock = Ecosystem::Uv.lockfile();
    assert_eq!(
        dx_notes(&err),
        ["one", "two"].map(|dir| format!("would create {dir}/{lock}; run dx generate --apply"))
    );
    assert!(!harness.workspace.join("one").join(lock).exists());
}

#[test]
fn generate_refreshes_a_pnpm_lock_that_lacks_a_declared_package() {
    let manifest = "{\"packageManager\": \"pnpm@9.1.0\", \"dependencies\": {\"a\": \"1.0.0\", \"b\": \"1.0.0\"}}";
    let module = "module(name = \"app\")\nnpm = use_extension(\"@rules_dx//javascript:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//web:pnpm-lock.yaml\")\nuse_repo(npm, \"npm\")\n";
    let locked = |names: &[&str]| {
        let mut entries = String::new();
        let mut packages = String::new();
        for name in names {
            writeln!(
                entries,
                "      {name}: {{specifier: 1.0.0, version: 1.0.0}}"
            )
            .expect("write");
            writeln!(packages, "  {name}@1.0.0: {{}}").expect("write");
        }
        format!(
            "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n{entries}packages:\n{packages}snapshots:\n{packages}"
        )
    };
    let lock = format!("web/{}", Ecosystem::Npm.lockfile());
    let pending = format!("{lock} has no entry for b; run dx generate --apply");
    for (names, stale) in [(vec!["a"], true), (vec!["a", "b"], false)] {
        for (mode, args) in [
            ("check", vec!["generate"]),
            ("default", vec!["generate", "--apply"]),
        ] {
            let mut harness = Harness::new("generate-stale-pnpm-lock");
            harness.write_source("MODULE.bazel", module);
            harness.write_source("BUILD.bazel", "");
            harness.write_source("web/BUILD.bazel", "");
            harness.write_source(&format!("web/{}", manifest_of(Ecosystem::Npm)), manifest);
            harness.write_source(&lock, &locked(&names));
            harness.intended = Some(intended_witness(mode, true, "", ""));
            let (_, out, err) = harness.run(&args);
            let web = harness.workspace.join("web").display().to_string();
            let pnpm = backend::pnpm_label();
            let install = bazel_argv(
                "run",
                &[],
                &[
                    &pnpm,
                    "--",
                    "--node_options=--use-system-ca",
                    "--dir",
                    &web,
                    "install",
                    "--lockfile-only",
                ],
            );
            assert_eq!(
                harness.build_argv.borrow().contains(&install),
                stale && mode == "default",
                "{mode} {names:?} {out}{err}"
            );
            assert_eq!(
                dx_notes(&err).contains(&pending.as_str()),
                stale && mode == "check",
                "{mode} {names:?} {out}{err}"
            );
        }
    }
}

#[test]
fn generate_fails_when_a_pnpm_lock_cannot_be_read() {
    let lock = Ecosystem::Npm.lockfile();
    for args in [vec!["generate"], vec!["generate", "--apply"]] {
        let mut harness = Harness::new("generate-unreadable-pnpm-lock");
        harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
        harness.write_source("BUILD.bazel", "");
        harness.write_source(
            &format!("web/{}", manifest_of(Ecosystem::Npm)),
            "{\"dependencies\": {\"a\": \"1.0.0\"}}",
        );
        harness.write_source(&format!("web/{lock}"), "lockfileVersion: [");
        let mode = if args.len() == 1 { "check" } else { "default" };
        harness.intended = Some(intended_witness(mode, true, "", ""));
        let (code, out, err) = harness.run(&args);
        assert_eq!(code, 1i32, "{args:?} {out}{err}");
        assert!(err.contains(&format!("web/{lock}: ")), "{args:?} {err}");
    }
}

#[test]
fn a_uv_lock_that_fails_on_the_python_version_names_the_setting() {
    for (requires, named) in [
        (">=3.13", true),
        ("<3.12", true),
        (">=3.12.1", false),
        ("==3.12.*", false),
    ] {
        let mut harness = Harness::new("generate-seed-uv-python");
        harness.launch_codes = vec![2i32];
        harness.write_source(
            &format!("api/{}", manifest_of(Ecosystem::Uv)),
            &format!("[project]\nname = \"api\"\nrequires-python = \"{requires}\"\n"),
        );
        let runner = harness.runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let pinned = |name: &str| Some(harness.workspace.join(name).display().to_string());
        let closure = UvClosure {
            uv: pinned("uv"),
            python: pinned("python"),
            ..UvClosure::default()
        };
        let mut wiring = Wiring::default();
        seed_uv_lock(
            &mut harness.env(&runner, &mut out, &mut err),
            &mut wiring,
            &closure,
            "api",
            &format!("api/{}", Ecosystem::Uv.lockfile()),
        );
        let err = String::from_utf8_lossy(&err).into_owned();
        assert!(wiring.failed, "{requires} {err}");
        assert_eq!(
            err.contains(&format!(
                "api/pyproject.toml has requires-python = \"{requires}\""
            )),
            named,
            "{err}"
        );
        assert_eq!(err.contains("uv lock exited 2"), !named, "{err}");
    }
}

#[test]
fn generate_warns_when_a_locked_project_leaves_out_the_python_version() {
    let module = "module(name = \"app\")\nuv = use_extension(\"@rules_dx//python:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", lock = \"//:uv.lock\", pyproject = \"//:pyproject.toml\")\nuse_repo(uv, \"pypi\")\n";
    let lock = "version = 1\nrevision = 3\n\n[manifest]\nmembers = [\"app\", \"lib\"]\n\n[[package]]\nname = \"app\"\nversion = \"1\"\nsource = { virtual = \".\" }\n\n[[package]]\nname = \"lib\"\nversion = \"1\"\nsource = { editable = \"lib\" }\n";
    let project = |requires: &str| {
        format!("[project]\nname = \"app\"\nversion = \"1\"\nrequires-python = \"{requires}\"\n")
    };
    for (root, member, named) in [
        (">=3.12", ">=3.10", vec![]),
        (">=3.13", ">=3.10", vec!["pyproject.toml"]),
        (">=3.12", ">=3.13", vec!["lib/pyproject.toml"]),
    ] {
        for (mode, args) in [
            ("check", vec!["generate"]),
            ("default", vec!["generate", "--apply"]),
        ] {
            let mut harness = Harness::new("generate-uv-python-range");
            harness.write_source("MODULE.bazel", module);
            harness.write_source("BUILD.bazel", "");
            harness.write_source("lib/BUILD.bazel", "");
            harness.write_source(
                "pyproject.toml",
                &format!(
                    "{}\n[tool.uv.workspace]\nmembers = [\"lib\"]\n",
                    project(root)
                ),
            );
            harness.write_source("lib/pyproject.toml", &project(member));
            pin_uv(&mut harness);
            harness.write_source("uv.lock", lock);
            harness.intended = Some(intended_witness(mode, true, "", ""));
            let (code, out, err) = harness.run(&args);
            let notes = dx_notes(&err);
            let seen: Vec<&str> = notes
                .iter()
                .filter_map(|note| Some(note.split_once(" has requires-python")?.0))
                .collect();
            assert_eq!(seen, named, "{mode} {root} {member} {out}{err}");
            assert_eq!(code, 0i32, "{mode} {root} {member} {out}{err}");
        }
    }
}

#[test]
fn a_go_mod_without_go_sum_is_downloaded_only_with_apply() {
    let go = Ecosystem::Go;
    let project = |name: &str, mode: &str| {
        let mut harness = Harness::new(name);
        harness.write_source(
            "MODULE.bazel",
            "module(name = \"app\")\ngo_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.config(go_env = {\"GOPRIVATE\": \"corp.example.com\", \"GOWORK\": \"on\"})\n",
        );
        harness.write_source("BUILD.bazel", "");
        harness.write_source(
            go.manifest_name(),
            "module app\n\nrequire example.com/a v1.0.0\n",
        );
        harness.intended = Some(intended_witness(mode, true, "", ""));
        harness
    };
    let (_, checked_out, checked_err) =
        project("generate-go-sum-check", "check").run(&["generate"]);
    let would = format!("would create {}; run dx generate --apply", go.lockfile());
    assert!(
        dx_notes(&checked_err).contains(&would.as_str()),
        "{checked_out}{checked_err}"
    );

    let harness = project("generate-go-sum-apply", "default");
    let (code, out, err) = harness.run(&["generate", "--apply"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let builds = harness.build_argv.borrow();
    let run = builds
        .iter()
        .position(|argv| argv.ends_with(&["download".to_owned(), "all".to_owned()]))
        .expect("go run");
    let folder = harness.workspace.display().to_string();
    assert!(
        builds[run]
            .windows(4)
            .any(|args| args.iter().eq(["--", "-C", folder.as_str(), "mod"])),
        "{:?}",
        builds[run]
    );
    let seen = harness.seen_env.borrow();
    let last = |name: &str| {
        seen[run]
            .iter()
            .rfind(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(last("GOPRIVATE"), Some("corp.example.com"), "{out}{err}");
    assert_eq!(last("GOWORK"), Some("off"), "{out}{err}");
}

#[test]
fn a_uv_lock_that_uv_rejects_is_reported_and_apply_locks_it_again() {
    for (codes, applies, launches, failed, note) in [
        (vec![0i32], false, 1usize, false, None),
        (
            vec![1i32],
            false,
            1,
            false,
            Some("uv.lock is out of step with pyproject.toml; run dx generate --apply"),
        ),
        (vec![1i32, 0i32], true, 2, false, Some("wrote uv.lock")),
        (
            vec![2i32, 2i32],
            true,
            2,
            true,
            Some("uv.lock not checked: uv lock --check exited 2"),
        ),
    ] {
        let mut harness = Harness::new("generate-check-uv");
        harness.write_source("uv.lock", "version = 1\n");
        harness.launch_codes = codes.clone();
        let runner = harness.runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let pinned = |name: &str| Some(harness.workspace.join(name).display().to_string());
        let closure = UvClosure {
            uv: pinned("uv"),
            python: pinned("python"),
            ..UvClosure::default()
        };
        let mut wiring = Wiring::default();
        check_uv_lock(
            applies,
            &mut harness.env(&runner, &mut out, &mut err),
            &mut wiring,
            &closure,
            Ecosystem::Uv.lockfile(),
        );
        let err = String::from_utf8_lossy(&err).into_owned();
        assert_eq!(
            harness.build_argv.borrow().len(),
            launches,
            "{codes:?} {err}"
        );
        assert_eq!(wiring.failed, failed, "{codes:?} {err}");
        assert_eq!(
            dx_notes(&err),
            note.into_iter().collect::<Vec<_>>(),
            "{codes:?}"
        );
    }
}

#[test]
fn a_pnpm_lock_that_pnpm_rejects_is_reported_and_apply_locks_it_again() {
    let note = "pnpm-lock.yaml failed pnpm install --frozen-lockfile; run dx generate --apply";
    for (codes, applies, failed, expected) in [
        (vec![0i32], false, false, None),
        (vec![1i32], false, false, Some(note)),
        (vec![1i32, 0i32], true, false, Some("wrote pnpm-lock.yaml")),
        (
            vec![2i32],
            true,
            true,
            Some("pnpm-lock.yaml not checked: pnpm install --frozen-lockfile exited 2"),
        ),
    ] {
        let mut harness = Harness::new("generate-check-pnpm");
        harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
        harness.write_source("package.json", "{}");
        harness.write_source("pnpm-lock.yaml", "lockfileVersion: '9.0'\n");
        harness.launch_codes = codes.clone();
        let runner = harness.runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let request = GenerateRequest {
            bazel_options: Vec::new(),
            bazel_startup_options: Vec::new(),
            common: CommonOptions {
                color: ColorMode::Never,
                include_edits: false,
                max_findings: None,
                output: OutputMode::Text { quiet: false },
                quiet: false,
                reports: Vec::new(),
                verbose: false,
            },
            drop_deps: false,
            list_unresolved: false,
            mode: if applies {
                OperationMode::Apply
            } else {
                OperationMode::Check
            },
            targets: Vec::new(),
            workspace: None,
        };
        let mut wiring = Wiring::default();
        check_pnpm_lock(
            &request,
            &mut harness.env(&runner, &mut out, &mut err),
            &mut wiring,
            Ecosystem::Npm.lockfile(),
        );
        let err = String::from_utf8_lossy(&err).into_owned();
        assert_eq!(wiring.failed, failed, "{codes:?} {err}");
        match expected {
            Some(expected) => assert!(dx_notes(&err).contains(&expected), "{codes:?} {err}"),
            None => assert!(dx_notes(&err).is_empty(), "{codes:?} {err}"),
        }
    }
}

#[test]
fn an_accepted_pnpm_lock_is_asked_about_again_only_after_an_input_changes() {
    let mut harness = Harness::new("generate-pnpm-stamp");
    harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
    harness.write_source("package.json", "{}");
    harness.write_source("pnpm-lock.yaml", "lockfileVersion: '9.0'\n");
    harness.launch_codes = vec![0i32; 8];
    let request = GenerateRequest {
        bazel_options: Vec::new(),
        bazel_startup_options: Vec::new(),
        common: CommonOptions {
            color: ColorMode::Never,
            include_edits: false,
            max_findings: None,
            output: OutputMode::Text { quiet: false },
            quiet: false,
            reports: Vec::new(),
            verbose: false,
        },
        drop_deps: false,
        list_unresolved: false,
        mode: OperationMode::Check,
        targets: Vec::new(),
        workspace: None,
    };
    for (changed, content, launches) in [
        (None, "", 1usize),
        (None, "", 1),
        (Some("main.go"), "package main\n", 1),
        (Some("package.json"), "{\"name\": \"app\"}", 2),
        (Some("web/package.json"), "{}", 3),
        (Some(".npmrc"), "strict-peer-dependencies=true\n", 4),
        (Some(".pnpmfile.cjs"), "module.exports = {}\n", 5),
        (None, "", 6),
    ] {
        if let Some(file) = changed {
            harness.write_source(file, content);
        }
        let runner = harness.runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut wiring = Wiring::default();
        check_pnpm_lock(
            &request,
            &mut harness.env(&runner, &mut out, &mut err),
            &mut wiring,
            Ecosystem::Npm.lockfile(),
        );
        wiring.record_accepted_locks();
        assert_eq!(harness.build_argv.borrow().len(), launches, "{changed:?}");
    }
}

#[test]
fn a_lock_tool_runs_again_only_after_an_input_of_its_set_changes() {
    let harness = two_sets("lock-tool-stamp");
    let resolvers = two_resolvers();
    harness.write_source("php/composer.lock.json", "{}");
    harness.write_source("dart/pubspec.lock", "{}");
    let [composer, dart] = ["composer", "pub"].map(|ecosystem| {
        dx_families::hub(ecosystem)
            .and_then(|hub| hub.resolver.as_deref())
            .expect("resolver")
    });
    let launches = |resolver: &str| {
        let launcher = launcher_of(resolver);
        harness
            .build_argv
            .borrow()
            .iter()
            .filter(|argv| argv.first() == Some(&launcher))
            .count()
    };
    for (changed, content, composer_runs, dart_runs) in [
        (None, "", 1usize, 1usize),
        (None, "", 1, 1),
        (Some("README.md"), "about\n", 1, 1),
        (Some("php/composer.json"), "{\"name\": \"a/b\"}", 2, 1),
        (Some("dart/pubspec.lock"), "{ }", 2, 2),
        (Some(".bazelversion"), "1.0.0\n", 3, 3),
    ] {
        if let Some(file) = changed {
            harness.write_source(file, content);
        }
        script_launchers(&harness, &resolvers);
        let (_, out, err) = harness.run(&["generate", "--apply"]);
        assert_eq!(
            [launches(composer), launches(dart)],
            [composer_runs, dart_runs],
            "{changed:?}\n{out}{err}"
        );
    }
}
