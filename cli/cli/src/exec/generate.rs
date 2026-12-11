#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;
    use alloc::collections::BTreeSet;
    use core::fmt::Write as _;
    use dx_adopt::preflight::RULES_DX_DEPS;
    use dx_adopt::user_patches;
    use dx_plan::resolve::QueryResult;
    use dx_testing::cli;
    use std::collections::HashMap;

    struct ModuleAtRefresh<'a> {
        inner: FakeRunner,
        seen: RefCell<Vec<BTreeSet<String>>>,
        workspace: &'a Path,
    }

    impl dx_process::Runner for ModuleAtRefresh<'_> {
        fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
            self.inner.free_disk_bytes(path)
        }

        fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
            self.inner.pinned_tool(var)
        }

        fn run(
            &self,
            argv: &[String],
            cwd: &Path,
            env: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            if argv.iter().any(|arg| arg == "deps")
                && argv.iter().any(|arg| arg == "--lockfile_mode=update")
            {
                self.seen
                    .borrow_mut()
                    .push(dx_adopt::module_deps(self.workspace));
            }
            self.inner.run(argv, cwd, env)
        }
    }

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
        let settings = fs::read_to_string(harness.workspace.join("pnpm-workspace.yaml"))
            .expect("pnpm settings");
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
        let outside = dx_test_scratch::scratch("dx-generate-outside-rc-").expect("scratch");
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
    fn a_clean_check_skips_the_wiring_but_still_checks_the_locks() {
        let (mut harness, hub) = composer_set("generate-clean-notes");
        write_settled(&harness, &format!("php/{}", hub.manifest), "{}");
        harness.intended = Some(intended_witness("check", true, "", ""));
        let resolver = hub.resolver.as_deref().expect("resolver");
        let note =
            format!("dx: lock of web not checked: {resolver} is incompatible with this platform");
        let mut launches = Vec::new();
        for label in ["first", "second"] {
            harness
                .query
                .script_stdout(&format!("@{resolver}:lock incompatible\n"));
            let (code, out, err) = harness.run(&["generate"]);
            assert_eq!(code, 0i32, "{label}: {out}{err}");
            assert_eq!(err.matches(&note).count(), 1, "{label}: {err}");
            launches.push(harness.build_argv.borrow().len());
        }
        assert_eq!(launches[1], launches[0], "the second check is a clean hit");
        let calls = harness.query.calls.borrow();
        assert_eq!(calls.len(), 2, "every check probes the resolver: {calls:?}");
    }

    #[test]
    fn a_clean_record_keeps_the_notes_around_the_lock_checks() {
        let mut wiring = Wiring::default();
        let mut err = Vec::new();
        for note in ["before", "lock", "after"] {
            wiring.info(&mut err, note.to_owned());
        }
        let body = clean_body(&wiring, 1..2);
        assert_eq!(
            recorded_notes(&body),
            Some((vec!["before".to_owned()], vec!["after".to_owned()]))
        );
        assert_eq!(recorded_notes(b"clean\n[\"old\"]"), None, "an older record");
    }

    fn module_launches(harness: &Harness) -> usize {
        harness
            .build_argv
            .borrow()
            .iter()
            .filter(|argv| {
                argv.iter().any(|arg| arg == "mod") && argv.iter().any(|arg| arg == "deps")
            })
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

    fn module_lock(harness: &Harness) -> String {
        fs::read_to_string(harness.workspace.join("MODULE.bazel.lock")).expect("lock")
    }

    #[test]
    fn generate_check_fails_a_stale_module_lock_without_writing_it() {
        for (name, recorded, want, steps) in [
            ("stale", "fresh\n", 1i32, vec![vec!["deps"]]),
            ("current", "kept\n", 0i32, vec![vec!["deps"], vec!["tidy"]]),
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
        let module = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
        assert!(
            module.contains(&format!(
                "cargo_lock = \"//:{}\"",
                Ecosystem::Cargo.lockfile()
            )),
            "{module}"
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

    fn lock_set(
        name: &str,
        ecosystem: &str,
        manifest: &str,
    ) -> (Harness, &'static dx_families::Hub) {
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

    fn composer_set(name: &str) -> (Harness, &'static dx_families::Hub) {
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
    fn check_compares_a_current_lock_and_fetches_nothing() {
        let (harness, hub) = composer_set("check-lock-current");
        let (code, out, err) = harness.run(&["check"]);
        let resolver = hub.resolver.as_deref().expect("resolver");
        let runs = resolver_runs(&harness, resolver);
        assert_eq!(runs.len(), 1, "{runs:?}\n{out}{err}");
        let dir = harness.workspace.join("php");
        assert!(
            runs[0].ends_with(&[
                "--".to_owned(),
                "--dir".to_owned(),
                dir.to_string_lossy().into_owned(),
                "--check".to_owned()
            ]),
            "{runs:?}"
        );
        assert!(!err.contains("lock of web"), "{err}");
        assert!(
            !harness
                .build_argv
                .borrow()
                .iter()
                .any(|argv| argv.iter().any(|arg| arg == "fetch")),
            "{code}"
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
            ["generate", "--", "--config=ci", "--jobs=3"],
            ["check", "--", "--config=ci", "--jobs=3"],
        ] {
            let (harness, hub) = composer_set(&format!("lock-options-{}", words[0]));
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
                    "--check".to_owned()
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
    fn check_skips_a_resolver_that_is_incompatible_with_the_platform() {
        let (mut harness, hub) = composer_set("check-lock-incompatible");
        harness.app_code = Some(1i32);
        let resolver = hub.resolver.as_deref().expect("resolver");
        harness
            .query
            .script_stdout(&format!("@{resolver}:lock incompatible\n"));
        let (code, out, err) = harness.run(&["check"]);
        assert!(resolver_runs(&harness, resolver).is_empty(), "{out}{err}");
        let calls = harness.query.calls.borrow();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(calls[0].iter().any(|arg| arg == "cquery"), "{calls:?}");
        assert_eq!(calls[0].last().map(String::as_str), Some(resolver));
        assert!(
            err.contains(&format!(
                "dx: lock of web not checked: {resolver} is incompatible with this platform"
            )),
            "{err}"
        );
        assert!(!err.contains("is stale"), "{code}{err}");
    }

    #[test]
    fn a_crashed_lock_tools_probe_fails_the_check() {
        for (code, args) in [
            (33i32, &["check"][..]),
            (37i32, &["check"][..]),
            (33i32, &["check", "--apply"][..]),
            (37i32, &["check", "--apply"][..]),
        ] {
            let (harness, hub) = composer_set(&format!("check-lock-probe-{code}-{}", args.len()));
            let resolver = hub.resolver.as_deref().expect("resolver");
            harness
                .query
                .script_failure(code, "FATAL: bazel ran out of memory and crashed\n");
            let (exit, out, err) = harness.run(args);
            assert_ne!(exit, 0i32, "{args:?} probe exit {code}\n{out}{err}");
            assert!(
                err.contains(&format!(
                    "lock of web not {}: {resolver} has no probe answer: bazel cquery exited {code}",
                    if args.len() == 1 { "checked" } else { "written" }
                )),
                "{args:?} probe exit {code}\n{err}"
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
    fn check_runs_the_built_launcher_without_bazel_run() {
        let (mut harness, hub) = composer_set("check-lock-launcher");
        harness.app_code = Some(1i32);
        let resolver = hub.resolver.as_deref().expect("resolver");
        script_launchers(&harness, &[resolver]);
        let (code, out, err) = harness.run(&["check"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(err.contains("dx: lock of web is stale"), "{err}");
        let dir = harness.workspace.join("php").to_string_lossy().into_owned();
        let launcher = launcher_of(resolver);
        let builds = harness.build_argv.borrow();
        let at = builds
            .iter()
            .position(|argv| argv.first() == Some(&launcher))
            .expect("launcher run");
        assert_eq!(
            builds[at],
            [launcher, "--dir".to_owned(), dir, "--check".to_owned()]
        );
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
        harness.intended = Some(intended_witness("check", true, "", ""));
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
    fn check_builds_every_resolver_in_one_bazel_build() {
        let harness = two_sets("check-lock-one-build");
        let resolvers = two_resolvers();
        script_launchers(&harness, &resolvers);
        let (_, out, err) = harness.run(&["check"]);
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
        let all_built = two_sets("check-lock-batch-built");
        drop(all_built.run(&["check"]));
        let batch = all_built
            .build_argv
            .borrow()
            .iter()
            .position(|argv| argv.ends_with(&resolvers.map(str::to_owned)))
            .expect("batch build");
        let mut harness = two_sets("check-lock-batch-unbuilt");
        harness.launch_codes = [vec![0i32; batch], vec![1i32, 0i32, 1i32, 0i32]].concat();
        let (code, out, err) = harness.run(&["check"]);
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
    fn check_fails_on_a_stale_lock_and_names_the_set() {
        let (mut harness, hub) = composer_set("check-lock-stale");
        harness.app_code = Some(1i32);
        let (code, out, err) = harness.run(&["check"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(
            err.contains("dx: lock of web is stale; run dx generate --apply"),
            "{err}"
        );
        let resolver = hub.resolver.as_deref().expect("resolver");
        assert_eq!(resolver_runs(&harness, resolver).len(), 1);
    }

    #[test]
    fn check_fails_on_a_stale_pub_lock_and_names_the_set() {
        let (mut harness, hub) = lock_set("check-pub-lock-stale", "pub", "name: app\n");
        harness.app_code = Some(1i32);
        let (code, out, err) = harness.run(&["check"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(
            err.contains("dx: lock of web is stale; run dx generate --apply"),
            "{err}"
        );
        let runs = resolver_runs(&harness, hub.resolver.as_deref().expect("resolver"));
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert!(runs[0].iter().any(|arg| arg == "--check"), "{runs:?}");
    }

    #[test]
    fn generate_skips_a_lock_set_outside_the_scope() {
        let (harness, hub) = composer_set("generate-lock-scoped");
        harness.write_source("web/BUILD.bazel", "");
        harness.write_source("php/BUILD.bazel", "");
        let resolver = hub.resolver.as_deref().expect("resolver");
        let (_, out, err) = harness.run(&["generate", "//web:all"]);
        assert!(resolver_runs(&harness, resolver).is_empty(), "{out}{err}");
        let (_, out_5, err_7) = harness.run(&["generate", "//php:all"]);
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
    fn a_resolver_that_breaks_fails_the_check() {
        let (mut harness, _) = composer_set("generate-lock-broken");
        harness.app_code = Some(2i32);
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(err.contains("lock of web not checked:"), "{err}");
        assert!(err.contains("exited 2"), "{err}");
    }

    #[test]
    fn a_resolver_that_does_not_build_fails_the_check_instead_of_calling_the_lock_stale() {
        let (mut harness, hub) = composer_set("generate-lock-unbuilt");
        harness.bazel_code = 1i32;
        harness.app_code = Some(1i32);
        let (code, out, err) = harness.run(&["check"]);
        let resolver = hub.resolver.as_deref().expect("resolver");
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(!err.contains("stale"), "{err}");
        assert!(
            err.contains(&format!(
                "lock of web not checked: {resolver} did not build: bazel exited 1"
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
        assert!(out_4.contains("\"code\":\"wiring_pending\""), "{out_4}");
        assert!(
            out_4.contains(&format!("would create {}", Ecosystem::Cargo.lockfile())),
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

    #[test]
    fn generate_apply_leaves_module_alone_while_no_family_has_a_module() {
        let mut harness = Harness::new("generate-family-apply");
        let module =
            "module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
        harness.write_source("MODULE.bazel", module);
        harness.write_source("app.sh", "");
        harness.intended = Some(intended_witness("default", true, "", ""));
        let (code, out, err) = harness.run(&["generate", "--apply"]);
        assert_eq!(code, 0i32, "{out}{err}");
        let after = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
        assert_eq!(user_patches::without_include(&after), module);
    }

    #[test]
    fn generate_apply_writes_a_missing_rules_dx_include_before_reading_the_module() {
        let mut harness = Harness::new("generate-include-missing");
        harness.write_source(
            "MODULE.bazel",
            "module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n\
             include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n",
        );
        harness.write_source("app.sh", "");
        harness.intended = Some(intended_witness("default", true, "", ""));
        let (code, out, err) = harness.run(&["generate", "--apply"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(
            harness
                .workspace
                .join("third_party/rules_dx/rules_dx.MODULE.bazel")
                .is_file()
        );
    }

    fn loading_workspace(name: &str, mode: &str) -> Harness {
        let mut harness = Harness::new(name);
        harness.write_source(
            "MODULE.bazel",
            "module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n",
        );
        harness.write_source(
            "web/BUILD.bazel",
            "load(\"@aspect_rules_ts//ts:defs.bzl\", \"ts_project\")\n",
        );
        harness.intended = Some(intended_witness(mode, true, "", ""));
        harness
    }

    #[test]
    fn generate_apply_declares_the_rule_sets_build_files_load() {
        let harness = loading_workspace("generate-loaded-apply", "default");
        let (code, out, err) = harness.run(&["generate", "--apply"]);
        assert_eq!(code, 0i32, "{out}{err}");
        let module = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
        let version = RULES_DX_DEPS
            .iter()
            .find(|entry| entry.0 == "aspect_rules_ts")
            .map(|entry| entry.1)
            .expect("pinned");
        assert!(
            module.contains(&format!(
                "bazel_dep(name = \"aspect_rules_ts\", version = \"{version}\")"
            )),
            "{module}"
        );
        assert!(
            module.contains("use_repo(rules_ts, \"npm_typescript\")"),
            "{module}"
        );
        let (code_7, out_3, err_6) = harness.run(&["generate", "--apply"]);
        assert_eq!(code_7, 0i32, "{out_3}{err_6}");
        let again = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
        assert_eq!(again, module);
    }

    #[test]
    fn generate_apply_refreshes_the_root_lock_after_the_module_is_edited() {
        let harness = loading_workspace("generate-loaded-refresh", "default");
        harness.write_source("MODULE.bazel.lock", "{}\n");
        let runner = ModuleAtRefresh {
            inner: harness.runner(),
            seen: RefCell::new(Vec::new()),
            workspace: &harness.workspace,
        };
        let inv = invocation(&["generate", "--apply"]);
        let code = harness.run_streams(&inv, &runner, &mut Vec::new(), &mut Vec::new());
        assert_eq!(code, 0i32);
        let seen = runner.seen.borrow();
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(
            seen.iter().all(|deps| deps.contains("aspect_rules_ts")),
            "{seen:?}"
        );
    }

    #[test]
    fn generate_check_reports_an_undeclared_loaded_rule_set() {
        let harness = loading_workspace("generate-loaded-check", "check");
        let (code, out, err) = harness.run(&["generate"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(err.contains("aspect_rules_ts"), "{err}");
        let module = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
        assert!(!module.contains("aspect_rules_ts"), "{module}");
    }

    #[test]
    fn generate_json_emits_one_error_per_generation_error() {
        for (name, args) in [
            (
                "generate-errors-apply",
                vec!["generate", "--apply", "--output=json"],
            ),
            ("generate-errors-check", vec!["generate", "--output=json"]),
        ] {
            let mut harness = Harness::new(name);
            let mode = if args.contains(&"--apply") {
                "default"
            } else {
                "check"
            };
            harness.bazel_code = 1i32;
            harness.intended = Some(intended_witness_failed(
                mode,
                r#"{"language":"cc","message":"boom"},{"language":"go","package":"pkg","message":"bad"}"#,
            ));
            let (code, out, err) = harness.run(&args);
            assert_eq!(code, 1i32, "{out}{err}");
            let events: Vec<serde_json::Value> = out
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            let failed: Vec<_> = events
                .iter()
                .filter(|item| item["code"] == "generation_failed")
                .collect();
            assert_eq!(failed.len(), 2, "{out}");
            assert_eq!(failed[0]["message"], "boom");
            assert!(failed[0].get("path").is_none(), "{out}");
            assert_eq!(failed[1]["path"], "pkg");
            assert_eq!(failed[1]["phase"], "execute");
            assert!(!out.contains("bazel_failed"), "{out}");
            assert!(!out.contains("results are incomplete"), "{out}");
            assert!(out.contains("\"results_complete\":false"), "{out}");
            assert!(out.contains("\"exit_code\":1"), "{out}");
        }
    }

    #[test]
    fn generate_text_with_generation_errors_exits_1() {
        let mut harness = Harness::new("generate-errors-text");
        harness.bazel_code = 1i32;
        harness.intended = Some(intended_witness_failed(
            "default",
            r#"{"language":"cc","message":"boom"}"#,
        ));
        let (code, out, err) = harness.run(&["generate", "--apply", "--output=text"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(!out.contains("boom"), "{out}");
    }

    #[test]
    fn generate_failure_without_witness_stays_incomplete() {
        for (name, bazel_code, exit_code) in [
            ("generate-json-ok", 0i32, 1i32),
            ("generate-json-fail", 2i32, 2i32),
        ] {
            let mut harness = Harness::new(name);
            harness.bazel_code = bazel_code;
            let (code, out, _) = harness.run(&["generate", "--output=json"]);
            assert_eq!(code, exit_code, "{out}");
            assert!(out.contains("\"command_started\""), "{out}");
            assert!(out.contains("\"command_finished\""), "{out}");
            assert!(out.contains("\"results_complete\":false"), "{out}");
            assert!(!out.contains("\"changes\""), "{out}");
            assert!(!out.contains("\"mutations\""), "{out}");
            assert!(!out.contains("\"event\":\"change\""), "{out}");
            assert!(!out.contains("\"event\":\"mutation\""), "{out}");
            if bazel_code == 0i32 {
                assert!(out.contains("\"code\":\"invalid_result\""), "{out}");
            }
        }
    }

    #[test]
    fn generate_success_without_witness_fails_closed_in_text() {
        let harness = Harness::new("generate-no-witness");
        let (code, out, err) = harness.run(&["generate", "--output=text"]);
        assert_eq!(code, 1i32, "{out}");
        assert!(err.contains("invalid_result"), "{err}");
        assert!(err.contains("without a result manifest"), "{err}");
        assert!(!out.contains("Modified"), "{out}");
    }

    #[test]
    fn generate_malformed_witness_fails_closed() {
        let mut harness = Harness::new("generate-malformed");
        harness.intended = Some(b"not json".to_vec());
        let (code, out, err) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 1i32, "{out}");
        assert!(err.contains("invalid_result"), "{err}");
        assert!(out.contains("\"code\":\"invalid_result\""), "{out}");
        assert!(!out.contains("\"event\":\"change\""), "{out}");
        assert!(!out.contains("\"event\":\"mutation\""), "{out}");
        assert!(out.contains("\"results_complete\":false"), "{out}");
    }

    #[test]
    fn generate_invalid_witness_fails_closed() {
        let mut harness = Harness::new("generate-invalid");
        harness.intended = Some(intended_witness("check", false, "", ""));
        let (code, _, err) = harness.run(&["generate", "--output=text"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("invalid_result"), "{err}");
    }

    #[test]
    fn generate_partial_default_reports_attempted_prefix() {
        let mut harness = Harness::generate_witness("xyz\n", "generate-partial");
        harness.bazel_code = 2i32;
        let (code, out, _) = harness.run(&["generate", "--apply", "--output=json"]);
        assert_eq!(code, 2i32, "{out}");
        assert!(out.contains("\"event\":\"change\""), "{out}");
        assert!(!out.contains("\"effect\":\"proposed\""), "{out}");
        assert!(out.contains("\"results_complete\":false"), "{out}");
        assert!(out.contains("\"exit_code\":2"), "{out}");
        assert!(out.contains("\"code\":\"bazel_failed\""), "{out}");
        assert!(out.contains("\"status\":2"), "{out}");
        let error_at = out.find("\"code\":\"bazel_failed\"").expect("bazel_failed");
        let finished_at = out
            .find("\"event\":\"command_finished\"")
            .expect("command_finished");
        assert!(error_at < finished_at, "{out}");
        let finished: serde_json::Value =
            serde_json::from_str(out.lines().last().expect("last line")).expect("json");
        assert_eq!(finished["event"], "command_finished", "{out}");
        assert_eq!(finished["changes"]["applied"], 1i32, "{out}");
        assert_eq!(finished["changes"]["refused"], 0i32, "{out}");
        assert_eq!(finished["changes"]["modify"], 1i32, "{out}");
    }

    #[test]
    fn generate_partial_default_text_lists_written_files() {
        let mut harness = Harness::generate_witness("xyz\n", "generate-partial-text");
        harness.bazel_code = 2i32;
        let (code, out, err) = harness.run(&["generate", "--apply", "--output=text"]);
        assert_eq!(code, 2i32, "{out}{err}");
        assert!(
            out.contains("Modified rust/tests/fixtures/hello/BUILD.bazel"),
            "{out}"
        );
    }

    #[test]
    fn generate_not_applied_text_reports_refused_on_stderr() {
        let harness = Harness::generate_witness("stale\n", "generate-not-applied-text");
        let (code, out, err) = harness.run(&["generate", "--apply", "--output=text"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(!out.contains("Modified"), "{out}");
        assert!(
            err.contains("Not applied: rust/tests/fixtures/hello/BUILD.bazel (write_mismatch)"),
            "{err}"
        );
    }

    #[test]
    fn generate_not_applied_mutation_fails() {
        let harness = Harness::generate_witness("stale\n", "generate-not-applied");
        let (code, out, err) = harness.run(&["generate", "--apply", "--output=json"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("\"effect\":\"refused\""), "{out}");
        assert!(out.contains("\"reason\":\"write_mismatch\""), "{out}");
        assert!(out.contains("\"exit_code\":1"), "{out}");
    }

    #[test]
    fn generate_kind_follows_the_gazelle_status() {
        use super::GazelleStatus::{Completed, Failed};
        assert_eq!(generate_kind(1, Completed, true), PhaseKind::Findings);
        assert_eq!(
            generate_kind(1, Completed, false),
            PhaseKind::GenerateFailed
        );
        assert_eq!(generate_kind(1, Failed(1), true), PhaseKind::GenerateFailed);
        assert_eq!(
            generate_kind(1, Failed(1), false),
            PhaseKind::GenerateFailed
        );
        assert_eq!(generate_kind(2, Failed(2), true), PhaseKind::Selection);
        assert_eq!(generate_kind(8, Failed(8), true), PhaseKind::Cancelled);
        assert_eq!(
            generate_kind(36, Failed(36), true),
            PhaseKind::GenerateFailed
        );
        assert_eq!(generate_kind(0, Completed, true), PhaseKind::Clean);
    }

    fn diff_exit_harness(name: &str, patch: Option<&[u8]>) -> Harness {
        let mut harness = Harness::new(name);
        harness.generate_code = Some(1i32);
        harness.patch = patch.map(<[u8]>::to_vec);
        harness.intended = Some(intended_witness(
            "check",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            "",
        ));
        harness
    }

    #[test]
    fn generate_check_exit_one_without_a_patch_is_a_tool_failure() {
        for (name, patch) in [
            ("generate-no-patch", None),
            ("generate-empty-patch", Some(&b""[..])),
        ] {
            let harness = diff_exit_harness(name, patch);
            let (_, out, err) = harness.run(&["generate", "--output=json"]);
            assert!(out.contains("\"code\":\"bazel_failed\""), "{out}{err}");
        }
    }

    #[test]
    fn generate_check_exit_one_with_a_patch_is_findings() {
        let harness = diff_exit_harness("generate-patch", Some(b"--- a\n+++ b\n"));
        let (code, out, err) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(!out.contains("bazel_failed"), "{out}");
        assert!(out.contains("\"event\":\"change\""), "{out}");
    }

    #[test]
    fn generate_check_failure_after_a_diff_reports_bazel_failed() {
        let mut harness = diff_exit_harness("generate-diff-exit-two", Some(b"--- a\n+++ b\n"));
        harness.generate_code = Some(2i32);
        let (code, out, err) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 2i32, "{out}{err}");
        assert!(out.contains("\"exit_code\":2"), "{out}");
        let error_at = out.find("\"code\":\"bazel_failed\"").expect("bazel_failed");
        let finished_at = out
            .find("\"event\":\"command_finished\"")
            .expect("command_finished");
        assert!(error_at < finished_at, "{out}");
    }

    #[test]
    fn generate_check_exit_one_with_a_clean_witness_is_a_failure() {
        let mut harness = Harness::new("generate-clean-exit-one");
        harness.generate_code = Some(1i32);
        harness.patch = Some(b"--- a\n+++ b\n".to_vec());
        harness.intended = Some(intended_witness("check", true, "", ""));
        let (code, out, err) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("\"code\":\"bazel_failed\""), "{out}");
        assert!(out.contains("\"exit_code\":1"), "{out}");
    }

    #[test]
    fn generate_witness_result_contradicting_files_fails_closed() {
        let mut harness = Harness::new("generate-contradicting-result");
        harness.intended = Some(intended_witness_with_result(
            "check",
            "clean",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            "",
        ));
        let (code, out, err) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("\"code\":\"invalid_result\""), "{out}");
        assert!(!out.contains("\"event\":\"change\""), "{out}");
    }

    #[test]
    fn generate_check_reports_changes_without_mutations() {
        let mut harness = Harness::new("generate-check-json");
        harness.intended = Some(intended_witness(
            "check",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            &intended_ignored("rust/tests/fixtures/hello/BUILD.bazel", "rust", "serde"),
        ));
        let (code, out, err) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("\"mode\":\"check\""), "{out}");
        assert!(out.contains("\"event\":\"change\""), "{out}");
        assert!(!out.contains("\"event\":\"mutation\""), "{out}");
        assert!(out.contains("\"code\":\"ignored_import\""), "{out}");
        assert!(!out.contains("\"mutations\""), "{out}");
        assert!(out.contains("\"exit_code\":1"), "{out}");
    }

    #[test]
    fn generate_check_reports_changes_despite_diff_exit() {
        let mut harness = Harness::new("generate-check-diff-exit");
        harness.intended = Some(intended_witness(
            "check",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            &intended_ignored("rust/tests/fixtures/hello/BUILD.bazel", "rust", "serde"),
        ));
        harness.bazel_code = 1i32;
        harness.patch = Some(b"--- a\n+++ b\n".to_vec());
        let (code, out, err) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(!out.contains("bazel_failed"), "{out}");
        assert!(out.contains("\"mode\":\"check\""), "{out}");
        assert!(out.contains("\"event\":\"change\""), "{out}");
        assert!(!out.contains("\"event\":\"mutation\""), "{out}");
        assert!(out.contains("\"code\":\"ignored_import\""), "{out}");
        assert!(!out.contains("\"mutations\""), "{out}");
        assert!(out.contains("\"exit_code\":1"), "{out}");
    }

    #[test]
    fn generate_check_text_lists_changes_and_clean_succeeds() {
        let mut harness = Harness::new("generate-check-text");
        harness.intended = Some(intended_witness(
            "check",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            "",
        ));
        let (code, out, err) = harness.run(&["generate", "--output=text"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(out.contains("Running generate for //..."), "{out}");
        assert!(
            out.contains("Modified rust/tests/fixtures/hello/BUILD.bazel"),
            "{out}"
        );

        let mut clean = Harness::new("generate-check-clean");
        clean.intended = Some(intended_witness("check", true, "", ""));
        let (code_6, out_2, err_5) = clean.run(&["generate", "--output=text"]);
        assert_eq!(code_6, 0i32, "{out_2}{err_5}");
        assert!(out_2.contains("Running generate for //..."), "{out_2}");
        assert!(!out_2.contains("Modified"), "{out_2}");
    }

    #[test]
    fn generate_incomplete_check_reports_nothing() {
        let mut harness = Harness::new("generate-incomplete-check");
        harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", "xyz\n");
        harness.intended = Some(intended_witness(
            "check",
            false,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            "",
        ));
        harness.bazel_code = 2i32;
        let (code, out, _) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 2i32, "{out}");
        assert!(!out.contains("\"event\":\"change\""), "{out}");
        assert!(!out.contains("\"event\":\"mutation\""), "{out}");
        assert!(out.contains("\"results_complete\":false"), "{out}");
        assert!(!out.contains("\"changes\""), "{out}");
    }

    #[test]
    fn generate_diff_renders_validated_patch_only() {
        let harness = Harness::generate_witness("xyz\n", "generate-diff");
        let (code, out, err) = harness.run(&["generate", "--apply", "--diff"]);
        assert_eq!(code, 0i32, "{err}");
        assert!(
            out.contains("rust/tests/fixtures/hello/BUILD.bazel"),
            "{out}"
        );
        assert!(out.contains("-abc"), "{out}");
        assert!(out.contains("+xyz"), "{out}");
        assert!(!out.contains("Running generate"), "{out}");
        assert!(!out.contains("Ignored import"), "{out}");
        assert_eq!(err, "", "{err}");
    }

    #[test]
    fn generate_diff_reports_an_empty_create_instead_of_an_unappliable_patch() {
        let mut harness = Harness::new("generate-diff-empty-create");
        harness.intended = Some(intended_witness(
            "default",
            true,
            &intended_create("new/BUILD.bazel", b""),
            "",
        ));
        let (code, out, err) = harness.run(&["generate", "--apply", "--diff"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert_eq!(out, "", "{out}");
        assert!(
            err.contains("cannot create empty \"new/BUILD.bazel\""),
            "{err}"
        );
        assert!(err.contains(CODE_DIFF_FAILED), "{err}");
    }

    #[test]
    fn generate_diff_renders_a_non_empty_create() {
        let mut harness = Harness::new("generate-diff-create");
        harness.write_source("new/BUILD.bazel", "# created\n");
        harness.intended = Some(intended_witness(
            "default",
            true,
            &intended_create("new/BUILD.bazel", b"# created\n"),
            "",
        ));
        let (code, out, err) = harness.run(&["generate", "--apply", "--diff"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(
            out,
            "--- /dev/null\n+++ b/new/BUILD.bazel\n@@ -0,0 +1,1 @@\n+# created\n"
        );
        assert_eq!(err, "", "{err}");
    }

    #[test]
    fn generate_dispatch_env_carries_scope_mode_and_witness() {
        let harness = Harness::generate_witness("xyz\n", "generate-dispatch");
        let (code, out, err) = harness.run(&["generate", "--apply", "//a:one", "--output=text"]);
        assert_eq!(code, 0i32, "{out}{err}");
        let seen = harness.seen_env.borrow();
        assert_eq!(seen.len(), 1, "{seen:?}");
        let env: HashMap<&str, &str> = seen[0]
            .iter()
            .map(|pair| (pair.0.as_str(), pair.1.as_str()))
            .collect();
        assert_eq!(
            env.get(GENERATE_ENV_SCOPE).copied(),
            Some(r#"[{"dirs":["a"],"element":"//a:one"}]"#),
            "{seen:?}"
        );
        assert_eq!(env.get(GENERATE_ENV_MODE).copied(), Some("default"));
        let intended = env
            .get(GENERATE_ENV_INTENDED)
            .copied()
            .expect("witness path");
        assert!(
            Path::new(intended)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json")),
            "{intended}"
        );
        assert_eq!(
            fs::read(intended).expect("witness bytes"),
            harness.intended.expect("canned witness"),
            "runner observes the dispatched witness path"
        );

        let mut check = Harness::new("generate-dispatch-check");
        check.intended = Some(intended_witness("check", true, "", ""));
        let (code_5, _, err_4) = check.run(&["generate", "--output=text"]);
        assert_eq!(code_5, 0i32, "{err_4}");
        let seen_2 = check.seen_env.borrow();
        assert_eq!(
            seen_2[0]
                .iter()
                .find_map(|pair| (pair.0 == GENERATE_ENV_MODE).then_some(pair.1.as_str())),
            Some("check"),
            "{seen_2:?}"
        );
    }

    #[test]
    fn generate_quiet_apply_prints_nothing() {
        let mut quiet = Harness::new("generate-quiet");
        quiet.intended = Some(intended_witness("default", true, "", ""));
        let (code, out, _) = quiet.run(&["generate", "--apply", "--quiet"]);
        assert_eq!(code, 0i32, "{out}");
        assert_eq!(out, "", "{out:?}");
    }

    #[test]
    fn generate_scoped_run_resolves_labels_without_queries() {
        let harness = Harness::generate_witness("xyz\n", "generate-scoped");
        let (code, out, err) = harness.run(&["generate", "--apply", "//a:one", "--output=text"]);
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("Running generate for //a:one"), "{out}");
        assert!(
            harness.query.calls.borrow().is_empty(),
            "label scope issues no ownership queries"
        );
    }

    #[test]
    fn generate_unresolvable_scope_fails_pre_exec() {
        let harness = Harness::new("generate-bad-scope");
        let (code, _, err) = harness.run(&["generate", "no/such/dir"]);
        assert_eq!(code, 2i32, "{err}");
    }

    #[test]
    fn generate_reports_and_conflicts_fail_pre_exec() {
        let harness = Harness::new("generate-report");
        let (code, _, err) = harness.run(&["generate", "--report=sarif=out.sarif"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("is not supported by dx generate"), "{err}");

        let harness_2 = Harness::new("generate-conflict");
        let (code_4, _, err_3) = harness_2.run(&["generate", "--", "--home_rc"]);
        assert_eq!(code_4, 2i32, "{err_3}");
    }

    #[test]
    fn generate_launch_failure_and_signal_are_operational() {
        let mut harness = Harness::new("generate-launchfail");
        harness.io_error = true;
        let (code, out, err) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(out.contains("launch_failed"), "{out}");

        let mut signalled = Harness::new("generate-signalled");
        signalled.signalled = true;
        let (code_3, _, err_2) = signalled.run(&["generate", "--output=text"]);
        assert_eq!(code_3, 1i32, "{err_2}");
        assert!(err_2.contains("bazel_signalled"), "{err_2}");
    }

    #[test]
    fn generate_default_checks_without_writing() {
        let mut harness = Harness::new("generate-default-check");
        harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", "xyz\n");
        harness.intended = Some(intended_witness(
            "check",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            "",
        ));
        let (code, out, err) = harness.run(&["generate", "--output=text"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("Running generate for //..."), "{out}");
        assert!(
            out.contains("Modified rust/tests/fixtures/hello/BUILD.bazel"),
            "{out}"
        );
        assert_eq!(
            fs::read(
                harness
                    .workspace
                    .join("rust/tests/fixtures/hello/BUILD.bazel")
            )
            .expect("source"),
            b"xyz\n",
            "default check leaves sources untouched"
        );
        assert_eq!(err, "", "{err}");
    }

    #[test]
    fn generate_default_check_json_reports_changes_without_mutations() {
        let mut harness = Harness::new("generate-default-check-json");
        harness.intended = Some(intended_witness(
            "check",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            "",
        ));
        let (code, out, err) = harness.run(&["generate", "--output=json"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(out.contains("\"mode\":\"check\""), "{out}");
        assert!(out.contains("\"event\":\"change\""), "{out}");
        assert!(!out.contains("\"event\":\"mutation\""), "{out}");
        assert!(out.contains("\"exit_code\":1"), "{out}");
    }

    fn generate_phase(harness: &Harness, words: &[&str]) -> PhaseRun {
        let parsed = dx_plan::args::parse(&cli::strings(words)).expect("parse");
        let inv =
            dx_plan::args::apply_here(&parsed, &harness.workspace, &harness.cwd).expect("here");
        let request = inv.generate_request().expect("generate request");
        let runner = harness.runner();
        let mut out = Vec::new();
        let mut err = Vec::new();
        execute_generate_phase(&request, harness.env(&runner, &mut out, &mut err))
    }

    #[test]
    fn generate_apply_phase_reports_its_modify_as_touched() {
        let harness = Harness::generate_witness("xyz\n", "generate-phase-effects");
        let run = generate_phase(&harness, &["generate", "--apply", "--output=text"]);
        assert_eq!(run.code, 0i32);
        assert_eq!(run.effects.changes, 1);
        assert_eq!(run.effects.applied, 1);
        assert_eq!(run.effects.not_applied, 0);
        assert!(run.effects.touched(), "{:?}", run.effects);
    }

    #[test]
    fn generate_launch_failure_and_signal_end_the_phase_as_host() {
        let mut launch_failed = Harness::new("generate-phase-launchfail");
        launch_failed.io_error = true;
        let mut signalled = Harness::new("generate-phase-signalled");
        signalled.signalled = true;
        for harness in [launch_failed, signalled] {
            let run = generate_phase(&harness, &["generate", "--output=text"]);
            assert_eq!(run.code, 1i32);
            assert_eq!(run.kind, PhaseKind::Host);
        }
    }

    #[test]
    fn generate_interrupted_without_manifest_ends_the_phase_as_cancelled() {
        let mut harness = Harness::new("generate-phase-interrupted");
        harness.generate_code = Some(8i32);
        let run = generate_phase(&harness, &["generate", "--output=text"]);
        assert_eq!(run.kind, PhaseKind::Cancelled);
    }

    #[test]
    fn generate_apply_phase_with_no_changes_is_untouched() {
        let mut harness = Harness::generate_witness("xyz\n", "generate-phase-untouched");
        harness.intended = Some(intended_witness("default", true, "", ""));
        let run = generate_phase(&harness, &["generate", "--apply", "--output=text"]);
        assert_eq!(run.code, 0i32);
        assert_eq!(run.kind, PhaseKind::Clean);
        assert_eq!(run.effects, PhaseEffects::default());
        assert!(!run.effects.touched());
    }

    #[test]
    fn generate_apply_writes_after_default_check_reports_drift() {
        let witness = || {
            intended_witness(
                "check",
                true,
                &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
                "",
            )
        };
        let mut harness = Harness::new("generate-apply-after-check");
        harness.write_source("rust/tests/fixtures/hello/BUILD.bazel", "xyz\n");
        harness.intended = Some(witness());
        let (code, _, _) = harness.run(&["generate", "--output=text"]);
        assert_eq!(code, 1i32);
        harness.intended = Some(intended_witness(
            "default",
            true,
            &intended_modify("rust/tests/fixtures/hello/BUILD.bazel", b"abc\n", b"xyz\n"),
            "",
        ));
        let (code_2, out, err) = harness.run(&["generate", "--apply", "--output=text"]);
        assert_eq!(code_2, 0i32, "{out}{err}");
        assert!(
            out.contains("Modified rust/tests/fixtures/hello/BUILD.bazel"),
            "{out}"
        );
    }
}

use core::cell::RefCell;
use core::ops::Range;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use dx_exec_core::common;
use dx_exec_core::common::{
    CODE_DIFF_FAILED, CODE_GENERATION_FAILED, CODE_INVALID_RESULT, Env, PhaseEffects, PhaseKind,
    PhaseRun, bazel_failure_code, check_stdout_write, emit_bazel_exit, emit_built, emit_event,
    kept_child, operational_output, pre_exec, resolve_failed, run_bazel_output,
};
use dx_exec_reports::uv_tools;
use dx_output::{
    FinishedCounts, OutputMode, change_value, command_finished, command_started, notice_value,
};
use dx_path::state::{GENERATE_CLEAN, MODULE_FRESH};
use dx_plan::args::Command;
use dx_plan::args::{GenerateRequest, Invocation};
use dx_plan::finalize::{FinalizeError, FinalizeInput, GazelleStatus, apply_within, finalize};
use dx_plan::generate::{ProjectedManifest, project, refused_lines, render_diff, text_lines};
use dx_plan::plan::{
    GENERATE_ENV_INTENDED, GENERATE_ENV_MODE, GENERATE_ENV_SCOPE, generate_scope_json,
    generate_scope_visits, intended_path, patch_path, plan_generate,
};
use dx_plan::reports::plan_reports;
use dx_plan::resolve::module_scan::ModuleScan;
use dx_plan::resolve::source_stamp::SourceStamp;
use dx_plan::resolve::{GraphCache, ResolvedScope, resolve_for_generate};
use dx_process::root_lock::{Freshness, RefreshError};
use dx_update::backend;
use std::env;
use std::fs;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

const CLEAN: &[u8] = b"clean\n";

#[derive(Default)]
struct Wiring {
    failed: bool,
    notices: Vec<dx_output::NoticeEvent>,
    pending: bool,
}

impl Wiring {
    const fn dirty(&self, apply: bool) -> bool {
        self.failed || (!apply && self.pending)
    }

    fn failed(&mut self, err: &mut dyn Write, message: String) {
        self.failed = true;
        self.say(
            err,
            dx_output::NoticeEvent::warning("wiring_failed", message),
        );
    }

    fn info(&mut self, err: &mut dyn Write, message: String) {
        self.say(err, dx_output::NoticeEvent::info("wiring", message));
    }

    fn pending(&mut self, err: &mut dyn Write, message: String) {
        self.pending = true;
        self.say(
            err,
            dx_output::NoticeEvent::warning("wiring_pending", message),
        );
    }

    fn say(&mut self, err: &mut dyn Write, notice: dx_output::NoticeEvent) {
        dx_output::write_stderr(err, format_args!("dx: {}\n", notice.message));
        self.notices.push(notice);
    }
}

struct Generated {
    bazel_code: i32,
    gazelle: GazelleStatus,
    projected: ProjectedManifest,
}

fn bazel_failed_message(code: i32) -> String {
    format!("Bazel generate failed with exit {code}; results are incomplete")
}

fn finish_incomplete_generate(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    code: i32,
) -> i32 {
    if output == OutputMode::Json {
        if code != 0i32
            && let Err(exit) = emit_bazel_exit(
                out,
                bazel_failure_code(code),
                &bazel_failed_message(code),
                code,
            )
        {
            return kept_child(err, code, exit);
        }
        let finished = command_finished(
            code,
            &FinishedCounts {
                results_complete: Some(false),
                ..FinishedCounts::default()
            },
        );
        if let Err(exit) = emit_event(out, &finished) {
            return kept_child(err, code, exit);
        }
    }
    code
}

fn wire_module(
    request: &GenerateRequest,
    env: &mut Env<'_>,
) -> (Wiring, Option<Vec<&'static str>>) {
    let mut wiring = Wiring::default();
    let workspace = env.workspace;
    let apply = request.applies();
    wire_user_patches(workspace, apply, env.err, &mut wiring);
    let unlocked = match dx_adopt::unlocked_manifests(workspace) {
        Ok(unlocked) => unlocked,
        Err(error) => {
            wiring.failed(env.err, format!("lock hubs not read: {error}"));
            return (wiring, None);
        }
    };
    let mut seeded_cargo = false;
    for manifest in &unlocked {
        let lock = lock_for(manifest);
        if !apply {
            wiring.pending(
                env.err,
                format!("would create {lock}; run dx generate --apply"),
            );
        } else if *manifest == manifest_of(Ecosystem::Cargo) {
            match dx_atomic_fs::write_atomic(&workspace.join(lock), b"") {
                Ok(()) => seeded_cargo = true,
                Err(error) => {
                    wiring.failed(env.err, format!("{lock} not created: {error}"));
                }
            }
        } else if *manifest == manifest_of(Ecosystem::Npm) {
            seed_pnpm_lock(request, env, &mut wiring);
        } else if let Some(hub) = resolver_hub(manifest) {
            seed_resolver_lock(request, env, &mut wiring, hub);
        } else {
            seed_uv_lock(request, env, &mut wiring);
        }
    }
    let hubs = dx_adopt::plan_lock_hubs(workspace).map(|hubs| (hubs.notes, hubs.edit));
    if matches!(hubs, Ok((_, Some(_)))) && !has_root_build(workspace) {
        wiring.pending(
            env.err,
            "the lock labels need a root BUILD.bazel; run dx init --apply".to_owned(),
        );
    }
    wire(
        workspace,
        apply,
        env.err,
        &mut wiring,
        "lock files",
        "stanzas for the lock files at the root",
        hubs,
    );
    seed_cargo_builds(workspace, apply, env.err, &mut wiring);
    wire_pnpm_settings(workspace, apply, env.err, &mut wiring);
    wire_avro_cpp(workspace, apply, env.err, &mut wiring);
    if seeded_cargo {
        fill_cargo_lock(request, env, &mut wiring);
    }
    (wiring, Some(unlocked))
}

/// Gazelle loads `@<hub>//<package>:data.bzl` only into an existing BUILD file, so new Cargo packages get an empty one.
fn seed_cargo_builds(workspace: &Path, apply: bool, err: &mut dyn Write, wiring: &mut Wiring) {
    for dir in dependency_sets::unbuilt_cargo_packages(workspace) {
        if dir == "." {
            continue;
        }
        let build = format!("{dir}/BUILD.bazel");
        if !apply {
            wiring.pending(
                err,
                format!("would create {build}; run dx generate --apply"),
            );
        } else if let Err(error) = dx_atomic_fs::write_atomic(&workspace.join(&build), b"") {
            wiring.failed(err, format!("{build} not created: {error}"));
        } else {
            wiring.info(err, format!("wrote {build}"));
        }
    }
}

fn crate_inputs_visited(workspace: &Path, resolved: &ResolvedScope) -> bool {
    let Ok(Some(registry)) = dependency_sets::load(workspace) else {
        return false;
    };
    registry
        .sets
        .iter()
        .filter(|set| set.ecosystem == Ecosystem::Cargo)
        .flat_map(|set| set.manifests.iter().chain(&set.locks))
        .any(|file| {
            let dir = file.rsplit_once('/').map_or(".", |(dir, _)| dir);
            generate_scope_visits(resolved, dir)
        })
}

fn root_lock(request: &GenerateRequest, env: &mut Env<'_>, wiring: &mut Wiring, at_root: bool) {
    use dx_process::root_lock::{self, ROOT_LOCK, ROOT_MODULE, RootLock, Tidiness};
    let head = dx_process::BazelHead::default().with_startup(request.bazel_head().startup);
    if !env.workspace.join(ROOT_LOCK).exists() {
        return;
    }
    let apply = request.applies();
    let scan = RefCell::new(None);
    let cache = |variant: &str| {
        let mut slot = scan.borrow_mut();
        let scanned = slot.get_or_insert_with(|| {
            ModuleScan::new(env.workspace, &head.startup, &module_flags(&head))
        });
        module_fresh(scanned, &head, variant)
    };
    if !apply {
        let checked = fresh_unless_cached(&cache("check"), || {
            root_lock::check(env.runner, env.workspace, &head)
        });
        match checked {
            Ok(Freshness::Stale { code }) => {
                wiring.pending(
                    env.err,
                    format!(
                        "{ROOT_LOCK} is stale: bazel mod deps --lockfile_mode=error exited {code}; run dx generate --apply"
                    ),
                );
                return;
            }
            Ok(_) => {}
            Err(error) => {
                wiring.failed(env.err, format!("{ROOT_LOCK} not checked: {error}"));
                return;
            }
        }
    }
    if at_root {
        match root_lock::tidy(env.runner, env.workspace, &head, apply) {
            Ok(Tidiness::Tidied) => {
                drop(scan.take());
                wiring.info(env.err, format!("tidied {ROOT_MODULE}"));
            }
            Ok(Tidiness::Untidy) => wiring.pending(
                env.err,
                format!(
                    "{ROOT_MODULE} is not tidy: bazel mod tidy rewrites it; run dx generate --apply"
                ),
            ),
            Ok(_) => {}
            Err(error) => wiring.failed(env.err, format!("{ROOT_MODULE} not tidied: {error}")),
        }
    }
    if apply {
        let refresh_cache = cache("refresh");
        let refreshed = if refresh_cache.read().is_some() {
            Ok(RootLock::Unchanged)
        } else {
            let run = root_lock::refresh(env.runner, env.workspace, &head);
            if matches!(run, Ok(RootLock::Unchanged)) {
                refresh_cache.write(b"unchanged\n");
            }
            run
        };
        match refreshed {
            Ok(RootLock::Rewritten) => {
                drop(scan.take());
                wiring.info(env.err, format!("refreshed {ROOT_LOCK}"));
            }
            Ok(_) => {}
            Err(error) => {
                wiring.failed(env.err, format!("{ROOT_LOCK} not refreshed: {error}"));
            }
        }
    }
}

fn module_flags(head: &dx_process::BazelHead) -> Vec<String> {
    let mut flags = head.argv("mod");
    flags.extend(
        user_rcs()
            .into_iter()
            .filter_map(|rc| fs::read_to_string(rc).ok()),
    );
    flags
}

fn user_rcs() -> Vec<PathBuf> {
    let home = env::var_os("HOME").map(|home| Path::new(&home).join(".bazelrc"));
    home.into_iter()
        .chain([PathBuf::from("/etc/bazel.bazelrc")])
        .collect()
}

fn module_fresh(scan: &ModuleScan, head: &dx_process::BazelHead, variant: &str) -> GraphCache {
    let key = [variant.to_owned(), head.argv("mod").join("\0")];
    GraphCache::for_module_scan(scan, &format!("{MODULE_FRESH}/{variant}"), &key)
}

fn fresh_unless_cached(
    cache: &GraphCache,
    check: impl FnOnce() -> Result<Freshness, RefreshError>,
) -> Result<Freshness, RefreshError> {
    if cache.read().is_some() {
        return Ok(Freshness::Current);
    }
    let checked = check();
    if matches!(checked, Ok(Freshness::Current)) {
        cache.write(b"current\n");
    }
    checked
}

fn lock_sets(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring,
    unlocked: &[&str],
    resolved: &ResolvedScope,
) {
    let sets = match dx_adopt::resolver_sets(env.workspace) {
        Ok(sets) => sets,
        Err(error) => {
            wiring.failed(env.err, format!("lock sets not read: {error}"));
            return;
        }
    };
    let apply = request.applies();
    let head = super::lock_tools::keep_analysis_state(request.bazel_head());
    let run_env = backend::resolver_env(env.workspace, &head);
    let run_env_3: Vec<(&str, &str)> = run_env
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    let sets_2: Vec<_> = sets
        .into_iter()
        .filter(|set| {
            !(set.dir == "." && unlocked.contains(&set.manifest))
                && generate_scope_visits(resolved, &set.dir)
        })
        .collect();
    let mut resolvers: Vec<&str> = sets_2.iter().map(|set| set.resolver).collect();
    resolvers.sort_unstable();
    resolvers.dedup();
    let readiness = super::lock_tools::ready(
        env.query_runner,
        env.runner,
        env.workspace,
        &head,
        &run_env_3,
        &resolvers,
    );
    let done = if apply { "written" } else { "checked" };
    for set in sets_2 {
        let launcher = match readiness.get(set.resolver) {
            Some(&super::lock_tools::Resolver::Incompatible) => {
                wiring.info(
                    env.err,
                    format!(
                        "lock of {} not {done}: {} is incompatible with this platform",
                        set.name, set.resolver
                    ),
                );
                continue;
            }
            Some(super::lock_tools::Resolver::Unbuilt(detail)) => {
                wiring.failed(
                    env.err,
                    format!("lock of {} not {done}: {detail}", set.name),
                );
                continue;
            }
            Some(super::lock_tools::Resolver::Built(launcher)) => launcher.as_deref(),
            None => None,
        };
        let path = env.workspace.join(&set.dir);
        let (Some(dir), Some(workspace)) = (path.to_str(), env.workspace.to_str()) else {
            wiring.failed(
                env.err,
                format!("lock of {} not {done}: non-UTF-8 path", set.name),
            );
            continue;
        };
        let argv = super::lock_tools::run_argv(&head, set.resolver, launcher, dir, !apply);
        let mut set_env = run_env_3.clone();
        if launcher.is_some() {
            set_env.extend(super::lock_tools::launcher_env(workspace));
        }
        match env.runner.run(&argv, env.workspace, &set_env) {
            Ok(status) if status.code == Some(0i32) => {}
            Ok(status) if !apply && status.code == Some(1i32) => wiring.pending(
                env.err,
                format!("lock of {} is stale; run dx generate --apply", set.name),
            ),
            Ok(status) => wiring.failed(
                env.err,
                format!(
                    "lock of {} not {done}: {} exited {}",
                    set.name,
                    set.resolver,
                    exit_text(status.code)
                ),
            ),
            Err(error) => wiring.failed(
                env.err,
                format!("lock of {} not {done}: {}: {error}", set.name, set.resolver),
            ),
        }
    }
}

pub(super) fn exit_text(code: Option<i32>) -> String {
    code.map_or_else(|| "by signal".to_owned(), |code| code.to_string())
}

fn wire_pnpm_settings(workspace: &Path, apply: bool, err: &mut dyn Write, wiring: &mut Wiring) {
    let paths = match dx_adopt::plan_pnpm_settings(workspace) {
        Ok(paths) => paths,
        Err(error) => {
            wiring.failed(err, format!("pnpm settings not planned: {error}"));
            return;
        }
    };
    for path in paths {
        if !apply {
            wiring.pending(
                err,
                format!("would create {path} with allowBuilds; run dx generate --apply"),
            );
            continue;
        }
        match dx_atomic_fs::write_atomic(&workspace.join(&path), dx_adopt::PNPM_SETTINGS.as_bytes())
        {
            Ok(()) => wiring.info(err, format!("wrote {path}")),
            Err(error) => wiring.failed(err, format!("{path} not created: {error}")),
        }
    }
}

fn wire_avro_cpp(workspace: &Path, apply: bool, err: &mut dyn Write, wiring: &mut Wiring) {
    let plan = match dx_adopt::plan_avro_cpp(workspace) {
        Ok(plan) => plan,
        Err(error) => {
            wiring.failed(err, format!("avro-cpp not wired: {error}"));
            return;
        }
    };
    for note in &plan.notes {
        wiring.info(err, note.clone());
    }
    for edit in &plan.edits {
        if !apply {
            wiring.pending(
                err,
                format!(
                    "{} would gain what avro_cc_library needs; run dx generate --apply",
                    edit.path
                ),
            );
        } else if let Err(error) = dx_adopt::write_edit_or_create(workspace, edit) {
            wiring.failed(err, format!("avro-cpp not wired: {error}"));
            return;
        } else {
            wiring.info(err, format!("wrote {}", edit.path));
        }
    }
}

fn wire_user_patches(workspace: &Path, apply: bool, err: &mut dyn Write, wiring: &mut Wiring) {
    let plan = match dx_adopt::plan_user_patches(workspace) {
        Ok(plan) => plan,
        Err(error) => {
            wiring.failed(err, format!("rules_dx patches not wired: {error}"));
            return;
        }
    };
    for note in &plan.notes {
        wiring.info(err, note.clone());
    }
    if apply {
        if let Err(error) = dx_adopt::write_edits_or_create(workspace, &plan.edits) {
            wiring.failed(err, format!("rules_dx patches not wired: {error}"));
            return;
        }
        for edit in &plan.edits {
            wiring.info(err, format!("wrote {}", edit.path));
        }
    } else {
        for edit in &plan.edits {
            wiring.pending(
                err,
                format!(
                    "{} does not match the rules_dx patches; run dx generate --apply",
                    edit.path
                ),
            );
        }
    }
    for path in &plan.removals {
        if !apply {
            wiring.pending(
                err,
                format!("{path} is not a rules_dx patch file any more; run dx generate --apply"),
            );
            continue;
        }
        match fs::remove_file(workspace.join(path)) {
            Ok(()) => wiring.info(err, format!("removed {path}")),
            Err(error) => wiring.failed(err, format!("{path} not removed: {error}")),
        }
    }
}

fn lock_for(manifest: &str) -> &'static str {
    if manifest == manifest_of(Ecosystem::Cargo) {
        Ecosystem::Cargo.lockfile()
    } else if manifest == manifest_of(Ecosystem::Npm) {
        Ecosystem::Npm.lockfile()
    } else if let Some(lock) = resolver_hub(manifest).and_then(|hub| hub.lock.as_deref()) {
        lock
    } else {
        Ecosystem::Uv.lockfile()
    }
}

fn resolver_hub(manifest: &str) -> Option<&'static dx_families::Hub> {
    dx_adopt::RESOLVER_LOCKS
        .iter()
        .filter_map(|ecosystem| dx_families::hub(ecosystem))
        .find(|hub| hub.manifest == manifest && hub.resolver.is_some())
}

fn seed_resolver_lock(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &mut Wiring,
    hub: &dx_families::Hub,
) {
    let (Some(lock), Some(resolver)) = (hub.lock.as_deref(), hub.resolver.as_deref()) else {
        return;
    };
    let Some(dir) = env.workspace.to_str() else {
        wiring.failed(env.err, format!("{lock} not created: non-UTF-8 path"));
        return;
    };
    let head = super::lock_tools::keep_analysis_state(request.bazel_head());
    if super::lock_tools::incompatible(env.query_runner, env.workspace, &head, resolver) {
        wiring.info(
            env.err,
            format!("{lock} not created: {resolver} is incompatible with this platform"),
        );
        return;
    }
    let argv = backend::resolver_run_argv(&head, resolver, dir);
    let run_env = backend::resolver_env(env.workspace, &head);
    let run_env_2: Vec<(&str, &str)> = run_env
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    report_seed(
        env.workspace,
        env.err,
        wiring,
        lock,
        &hub.ecosystem,
        env.runner.run(&argv, env.workspace, &run_env_2),
    );
}

fn manifest_of(ecosystem: Ecosystem) -> &'static str {
    ecosystem.manifest_name()
}

fn has_root_build(workspace: &Path) -> bool {
    workspace.join("BUILD").exists() || workspace.join("BUILD.bazel").exists()
}

fn seed_uv_lock(request: &GenerateRequest, env: &mut Env<'_>, wiring: &mut Wiring) {
    let closure = uv_tools::configured_uv_closure(
        env.runner,
        env.query_runner,
        env.workspace,
        &request.bazel_startup_options,
        false,
    );
    let argv = match backend::uv_lock_argv(Ecosystem::Uv.lockfile(), ".", &closure, false, false) {
        Ok(argv) => argv,
        Err(error) => {
            wiring.failed(
                env.err,
                format!("{} not created: {error}", Ecosystem::Uv.lockfile()),
            );
            return;
        }
    };
    let host = common::windows_env();
    let pairs: Vec<(&str, &str)> = host.iter().map(|pair| (pair.0, pair.1.as_str())).collect();
    report_seed(
        env.workspace,
        env.err,
        wiring,
        Ecosystem::Uv.lockfile(),
        "uv lock",
        env.runner.run_hermetic(&argv, env.workspace, &pairs),
    );
}

fn seed_pnpm_lock(request: &GenerateRequest, env: &mut Env<'_>, wiring: &mut Wiring) {
    let tool = dx_adopt::plan_pnpm_tool(env.workspace).map(|plan| (plan.notes, plan.edit));
    wire(
        env.workspace,
        true,
        env.err,
        wiring,
        "the pnpm tool",
        "the pnpm tool",
        tool,
    );
    let Some(dir) = env.workspace.to_str() else {
        wiring.failed(
            env.err,
            format!("{} not created: non-UTF-8 path", Ecosystem::Npm.lockfile()),
        );
        return;
    };
    let command = ["install".to_owned(), "--lockfile-only".to_owned()];
    let argv = backend::pnpm_run_argv(
        &super::lock_tools::keep_analysis_state(request.bazel_head()),
        false,
        dir,
        false,
        &command,
    );
    report_seed(
        env.workspace,
        env.err,
        wiring,
        Ecosystem::Npm.lockfile(),
        "pnpm install",
        env.runner.run(&argv, env.workspace, &[]),
    );
}

fn fill_cargo_lock(request: &GenerateRequest, env: &mut Env<'_>, wiring: &mut Wiring) {
    let manifest = env.workspace.join(manifest_of(Ecosystem::Cargo));
    let argv = backend::cargo_run_argv(
        &super::lock_tools::keep_analysis_state(request.bazel_head()),
        &dx_module_bazel::rules_dx_repo(env.workspace),
        &manifest.display().to_string(),
        &["generate-lockfile"],
    );
    report_seed(
        env.workspace,
        env.err,
        wiring,
        Ecosystem::Cargo.lockfile(),
        "cargo generate-lockfile",
        env.runner.run(&argv, env.workspace, &[]),
    );
}

fn report_seed(
    workspace: &Path,
    err: &mut dyn Write,
    wiring: &mut Wiring,
    lock: &str,
    tool: &str,
    status: io::Result<dx_process::ChildStatus>,
) {
    let written = fs::metadata(workspace.join(lock)).is_ok_and(|meta| meta.len() > 0);
    match status {
        Ok(status_inner) if status_inner.code == Some(0i32) && written => {
            wiring.info(err, format!("wrote {lock}"));
        }
        Ok(status_inner) if status_inner.code == Some(0i32) => wiring.failed(
            err,
            format!("{lock} is still empty after {tool}; run dx generate --apply again"),
        ),
        Ok(status_inner) => wiring.failed(
            err,
            format!(
                "{lock} not written: {tool} exited {}; run dx generate --apply again",
                status_inner
                    .code
                    .map_or_else(|| "by signal".to_owned(), |code| code.to_string())
            ),
        ),
        Err(error) => wiring.failed(err, format!("{lock} not written: {tool}: {error}")),
    }
}

fn wire(
    workspace: &Path,
    apply: bool,
    err: &mut dyn Write,
    wiring: &mut Wiring,
    what: &str,
    gain: &str,
    plan: Result<(Vec<String>, Option<dx_adopt::ModuleEdit>), dx_adopt::AdoptError>,
) {
    let (notes, edit) = match plan {
        Ok(plan_inner) => plan_inner,
        Err(error) => {
            wiring.failed(err, format!("{what} not wired: {error}"));
            return;
        }
    };
    for note in notes {
        wiring.info(err, note);
    }
    let Some(edit_2) = edit else {
        return;
    };
    if !apply {
        wiring.pending(
            err,
            format!("{} would gain {gain}; run dx generate --apply", edit_2.path),
        );
    } else if let Err(error) = dx_adopt::write_module_edit(workspace, &edit_2) {
        wiring.failed(err, format!("{what} not wired: {error}"));
    } else {
        wiring.info(err, format!("wrote {}", edit_2.path));
    }
}

pub(crate) fn execute_generate(invocation: &Invocation, env: Env<'_>) -> i32 {
    let request = match invocation.generate_request() {
        Ok(request) => request,
        Err(message) => {
            let Env {
                out,
                err,
                workspace: _workspace,
                runner: _runner,
                query_runner: _query_runner,
                temp_dir: _temp_dir,
                pid: _pid,
                nonce: _nonce,
                ci: _ci,
                audit_today: _audit_today,
                actions: _actions,
                proc_root: _proc_root,
                edit_commit_json: _edit_commit_json,
            } = env;
            return pre_exec(invocation.output, out, err, message.message());
        }
    };
    execute_generate_request(&request, env)
}

pub(crate) fn execute_generate_request(request: &GenerateRequest, env: Env<'_>) -> i32 {
    run_generate_request(
        request,
        env,
        &mut PhaseKind::Selection,
        &mut PhaseEffects::default(),
    )
}

pub(crate) fn execute_generate_phase(request: &GenerateRequest, env: Env<'_>) -> PhaseRun {
    let mut kind = PhaseKind::Selection;
    let mut effects = PhaseEffects::default();
    let code = run_generate_request(request, env, &mut kind, &mut effects);
    PhaseRun {
        code,
        kind,
        effects,
    }
}

fn run_generate_request(
    request: &GenerateRequest,
    mut env: Env<'_>,
    kind: &mut PhaseKind,
    effects: &mut PhaseEffects,
) -> i32 {
    match plan_reports(
        env.workspace,
        Command::Generate,
        &request.common.reports,
        &request.common.output,
    ) {
        Ok(_) => {}
        Err(error) => return pre_exec(request.common.output, env.out, env.err, &error.to_string()),
    }
    let resolved = match resolve_for_generate(&request.targets, env.workspace) {
        Ok(resolved) => resolved,
        Err(error) => return resolve_failed(request.common.output, env.out, env.err, &error),
    };
    let apply = request.applies();
    let clean_stamp =
        (!gazelle_writes(request)).then(|| clean_stamp(request, env.workspace, &resolved));
    let recorded = clean_stamp
        .as_ref()
        .and_then(SourceStamp::read)
        .and_then(|body| recorded_notes(&body));
    let unchanged = recorded.is_some();
    let (mut wiring, unlocked, after) = if let Some((before, after)) = recorded {
        (replay_notes(env.err, before), Some(Vec::new()), after)
    } else {
        let (wiring, unlocked) = wire_module(request, &mut env);
        (wiring, unlocked, Vec::new())
    };
    let locks_from = wiring.notices.len();
    if let Some(manifests) = unlocked.as_deref() {
        lock_sets(request, &mut env, &mut wiring, manifests, &resolved);
    }
    let locks = locks_from..wiring.notices.len();
    let Generated {
        bazel_code,
        projected,
        gazelle,
    } = match launch_generate(request, &mut env, kind, &resolved, unchanged) {
        Ok(generated) => generated,
        Err(exit) => return exit,
    };
    if unchanged {
        for note in after {
            wiring.info(env.err, note);
        }
    } else {
        wire(
            env.workspace,
            apply,
            env.err,
            &mut wiring,
            "loaded rule sets",
            "a bazel_dep for each rule set the BUILD files load",
            dx_adopt::plan_loaded_deps(env.workspace).map(|plan| (plan.notes, plan.edit)),
        );
    }
    let at_root = generate_scope_visits(&resolved, ".");
    let crate_inputs = at_root || crate_inputs_visited(env.workspace, &resolved);
    if apply || ((at_root || crate_inputs) && !unchanged) {
        root_lock(request, &mut env, &mut wiring, at_root);
    }
    let mut code = projected.exit_code(match gazelle {
        GazelleStatus::Failed(failed) => failed,
        GazelleStatus::Completed => 0,
    });
    if code == 0i32 && wiring.dirty(apply) {
        code = 1i32;
    }
    if let Some(stamp) = clean_stamp.as_ref().filter(|_| !unchanged)
        && code == 0i32
        && matches!(gazelle, GazelleStatus::Completed)
        && projected.is_clean()
        && (!apply || wiring.notices.is_empty())
    {
        stamp.write(&clean_body(&wiring, locks));
    }
    let next_kind = generate_kind(code, gazelle, projected.results_complete);
    *effects = PhaseEffects {
        changes: u64::try_from(projected.files.len()).unwrap_or(u64::MAX),
        applied: projected.applied(),
        not_applied: projected.not_applied(),
    };
    if request.common.output == OutputMode::Json {
        if let Err(exit) =
            emit_generate_events(request, &mut env, &wiring, &projected, gazelle, bazel_code)
        {
            return exit;
        }
        *kind = next_kind;
        let finished = command_finished(code, &projected.finished_counts());
        if let Err(exit) = emit_event(env.out, &finished) {
            return kept_child(env.err, bazel_code, exit);
        }
        return code;
    }
    if let Err(exit) = emit_generate_report(request, &mut env, &projected, bazel_code) {
        return exit;
    }
    *kind = next_kind;
    code
}

fn clean_body(wiring: &Wiring, locks: Range<usize>) -> Vec<u8> {
    let messages = |notices: &[dx_output::NoticeEvent]| -> Vec<String> {
        notices
            .iter()
            .map(|notice| notice.message.clone())
            .collect()
    };
    let before = wiring.notices.get(..locks.start).unwrap_or_default();
    let after = wiring.notices.get(locks.end..).unwrap_or_default();
    let mut body = CLEAN.to_vec();
    body.extend(serde_json::to_vec(&(messages(before), messages(after))).unwrap_or_default());
    body
}

fn recorded_notes(body: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    serde_json::from_slice(body.strip_prefix(CLEAN)?).ok()
}

fn replay_notes(err: &mut dyn Write, notes: Vec<String>) -> Wiring {
    let mut wiring = Wiring::default();
    for note in notes {
        wiring.info(err, note);
    }
    wiring
}

fn clean_stamp(
    request: &GenerateRequest,
    workspace: &Path,
    resolved: &ResolvedScope,
) -> SourceStamp {
    let key = [
        GENERATE_CLEAN.to_owned(),
        generate_scope_json(resolved),
        request.bazel_options.join("\0"),
        request.bazel_startup_options.join("\0"),
    ];
    SourceStamp::new(
        workspace,
        GENERATE_CLEAN,
        &key,
        &request.bazel_startup_options,
    )
}

fn gazelle_writes(request: &GenerateRequest) -> bool {
    request.applies() && request.writable.is_none()
}

fn launch_generate(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    resolved: &ResolvedScope,
    unchanged: bool,
) -> Result<Generated, i32> {
    let apply = gazelle_writes(request);
    let patch = patch_path(env.temp_dir, env.pid, env.nonce);
    let patch_arg = (!apply).then(|| patch.display().to_string());
    dx_atomic_fs::discard_file(&patch);
    let plan = match plan_generate(
        resolved,
        &request.bazel_options,
        !apply,
        &request.bazel_startup_options,
        patch_arg.as_deref(),
    ) {
        Ok(plan) => plan,
        Err(error) => {
            return Err(pre_exec(
                request.common.output,
                env.out,
                env.err,
                &format!("{error}"),
            ));
        }
    };
    *kind = PhaseKind::Tool;
    let mode = if apply { "default" } else { "check" };
    if request.common.output == OutputMode::Json {
        let requested = if request.applies() {
            "default"
        } else {
            "check"
        };
        emit_built(env.out, command_started("generate", requested))?;
    } else if request.chatty() {
        check_stdout_write(writeln!(env.out, "{}", plan.summary))?;
    }
    if unchanged {
        return Ok(Generated {
            bazel_code: 0i32,
            gazelle: GazelleStatus::Completed,
            projected: ProjectedManifest::clean(),
        });
    }
    let intended = intended_path(env.temp_dir, env.pid, env.nonce);
    let intended_str = intended.display().to_string();
    let scope_json = generate_scope_json(resolved);
    let dispatch = [
        (GENERATE_ENV_INTENDED, intended_str.as_str()),
        (GENERATE_ENV_SCOPE, scope_json.as_str()),
        (GENERATE_ENV_MODE, mode),
    ];
    let bazel_code = match run_bazel_output(
        request.common.output,
        env.out,
        env.err,
        env.workspace,
        env.runner,
        &plan.argv,
        &dispatch,
    ) {
        Ok(code) => code,
        Err(exit) => {
            dx_atomic_fs::discard_file(&intended);
            dx_atomic_fs::discard_file(&patch);
            *kind = PhaseKind::Host;
            return Err(exit);
        }
    };
    let patch_written = fs::metadata(&patch).is_ok_and(|meta| meta.len() > 0);
    dx_atomic_fs::discard_file(&patch);
    read_generated(request, env, kind, &intended, bazel_code, patch_written)
}

fn read_generated(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    intended: &Path,
    bazel_code: i32,
    patch_written: bool,
) -> Result<Generated, i32> {
    let apply = gazelle_writes(request);
    let Some(witness) = fs::read(intended).ok() else {
        if bazel_code != 0i32 {
            *kind = PhaseKind::from_bazel_exit(bazel_code, false);
            return Err(finish_incomplete_generate(
                request.common.output,
                env.out,
                env.err,
                bazel_code,
            ));
        }
        *kind = PhaseKind::Incomplete;
        return Err(operational_output(
            request.common.output,
            env.out,
            env.err,
            CODE_INVALID_RESULT,
            "generate completed without a result manifest",
        ));
    };
    let finalized = finalize(&FinalizeInput {
        bazel_code,
        check: !apply,
        intended_json: &witness,
        patch_written,
        workspace: env.workspace,
    })
    .map(|mut finalized| {
        if let (true, Some(writable)) = (request.applies(), request.writable.as_ref()) {
            apply_within(&mut finalized.manifest, env.workspace, writable);
        }
        finalized
    })
    .and_then(|finalized| {
        project(&finalized.manifest)
            .map(|projected| (projected, finalized.gazelle))
            .map_err(FinalizeError::Invalid)
    });
    let (projected, gazelle) = match finalized {
        Ok(result) => result,
        Err(FinalizeError::IncompleteCheck) => {
            *kind = if bazel_code == 0i32 {
                PhaseKind::Incomplete
            } else {
                failed_generate(PhaseKind::from_bazel_exit(bazel_code, false))
            };
            return Err(finish_incomplete_generate(
                request.common.output,
                env.out,
                env.err,
                bazel_code,
            ));
        }
        Err(error) => {
            *kind = PhaseKind::Incomplete;
            return Err(operational_output(
                request.common.output,
                env.out,
                env.err,
                CODE_INVALID_RESULT,
                &format!("invalid generation manifest: {error}"),
            ));
        }
    };
    Ok(Generated {
        bazel_code,
        gazelle,
        projected,
    })
}

fn emit_generate_events(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    wiring: &Wiring,
    projected: &ProjectedManifest,
    gazelle: GazelleStatus,
    bazel_code: i32,
) -> Result<(), i32> {
    for file in projected.sorted_files() {
        let (effect, reason) = ProjectedManifest::effect_of(file);
        let change = change_value(&file.change, effect, reason, request.common.include_edits);
        if let Err(exit) = emit_event(env.out, &change) {
            return Err(kept_child(env.err, bazel_code, exit));
        }
    }
    for notice in wiring.notices.iter().chain(&projected.notices) {
        if let Err(exit) = emit_event(env.out, &notice_value(notice)) {
            return Err(kept_child(env.err, bazel_code, exit));
        }
    }
    for generation_error in &projected.errors {
        let package = generation_error
            .package
            .as_deref()
            .filter(|path| !path.is_empty());
        if let Err(exit) = emit_built(
            env.out,
            dx_output::generation_error_event(
                CODE_GENERATION_FAILED,
                &generation_error.message,
                package,
                Some("execute"),
                &dx_output::GenerationDetail {
                    language: &generation_error.language,
                    kind: generation_error.kind.as_deref(),
                    import: generation_error.import.as_deref(),
                    fix: generation_error
                        .fix
                        .as_ref()
                        .map(|fix| (fix.0.as_str(), fix.1.as_str())),
                },
            ),
        ) {
            return Err(kept_child(env.err, bazel_code, exit));
        }
    }
    if let (GazelleStatus::Failed(failed), true) = (gazelle, projected.errors.is_empty())
        && let Err(exit) = emit_bazel_exit(
            env.out,
            bazel_failure_code(failed),
            &bazel_failed_message(failed),
            failed,
        )
    {
        return Err(kept_child(env.err, bazel_code, exit));
    }
    Ok(())
}

fn emit_generate_report(
    request: &GenerateRequest,
    env: &mut Env<'_>,
    projected: &ProjectedManifest,
    bazel_code: i32,
) -> Result<(), i32> {
    if request.common.output == OutputMode::Diff {
        match render_diff(projected) {
            Ok(patch) => {
                if let Err(exit) = check_stdout_write(env.out.write_all(patch.as_bytes())) {
                    return Err(kept_child(env.err, bazel_code, exit));
                }
            }
            Err(error) => {
                return Err(operational_output(
                    request.common.output,
                    env.out,
                    env.err,
                    CODE_DIFF_FAILED,
                    &format!("failed to render generate patch: {error}"),
                ));
            }
        }
    } else {
        for line in text_lines(projected) {
            if let Err(exit) = check_stdout_write(writeln!(env.out, "{line}")) {
                return Err(kept_child(env.err, bazel_code, exit));
            }
        }
        for line in refused_lines(projected) {
            dx_output::write_stderr(env.err, format_args!("{line}\n"));
        }
    }
    Ok(())
}

const fn failed_generate(kind: PhaseKind) -> PhaseKind {
    match kind {
        PhaseKind::Incomplete | PhaseKind::Tool => PhaseKind::GenerateFailed,
        other @ (PhaseKind::Clean
        | PhaseKind::Findings
        | PhaseKind::NonConvergence
        | PhaseKind::Selection
        | PhaseKind::Report
        | PhaseKind::Compile
        | PhaseKind::Host
        | PhaseKind::Cancelled
        | PhaseKind::GenerateFailed) => other,
    }
}

fn generate_kind(code: i32, gazelle: GazelleStatus, results_complete: bool) -> PhaseKind {
    if let GazelleStatus::Failed(failed) = gazelle {
        failed_generate(PhaseKind::from_bazel_exit(failed, false))
    } else if !results_complete {
        PhaseKind::GenerateFailed
    } else if code != 0 {
        PhaseKind::Findings
    } else {
        PhaseKind::Clean
    }
}
