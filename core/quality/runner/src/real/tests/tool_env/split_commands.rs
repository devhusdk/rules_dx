use super::case_tools::case_tool;
use super::clean_runs::nothing;
use super::plan_asserts::{assert_made, assert_wrappers, drop_short_tmp, planned_argv};
use super::recording::{
    full_runner_spawn, full_runner_spawns, planned_check, planned_steps, recorded, text_of,
};
use super::{CLEAN_RUN, WRAPPERS, all_cases};
use crate::real::RealTool;
use crate::real::Surroundings;
use crate::real::explicit_steps::staged_path;
use crate::real::real_fixtures::backend_for;
use crate::real::real_fixtures::plain_tool;
use crate::real::resolves_launcher;
use crate::real::sole;
use crate::real::split_stage;
use alloc::collections::BTreeSet;
use quality_exec::expanded;
use quality_exec::launcher;
use quality_exec::schema::Command;
use quality_exec::schema::FILES;
use quality_exec::schema::SCRATCH;
use quality_exec::schema::SCRATCH_JSON;
use std::path::Path;
use std::path::PathBuf;
use std::sync::PoisonError;

#[test]
fn split_commands_spawn_what_the_full_runner_spawns() {
    let _serial = dx_testing::serial();
    let exec_root = std::env::current_dir().expect("exec root");
    let exec_root_text = text_of(exec_root.as_os_str());
    let root = dx_test_scratch::tempdir("split-spawns");
    for case in all_cases() {
        WRAPPERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        let tool_id = case.tool_id;
        let label = format!("{tool_id} {}", case.capability);
        let (planned_tool, runfiles) = case_tool(case, root.path());
        let steps = planned_steps(
            tool_id,
            planned_tool,
            case.capability,
            case.file,
            Vec::new(),
        );
        let (spawned_tool, _) = case_tool(case, root.path());
        *CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner) = case.clean_run;
        let spawns = full_runner_spawns(tool_id, spawned_tool, case.capability, case.file);
        assert_eq!(steps.len(), spawns.len(), "{label} spawns one per step");
        for (command, (argv, cwd, env)) in steps.iter().zip(spawns) {
            let scratch: PathBuf = cwd
                .ancestors()
                .find(|dir| dir.join(&command.cwd) == cwd)
                .expect("cwd under the scratch root")
                .components()
                .collect();
            let scratch_text = text_of(scratch.as_os_str());
            let expand = |template: &str| expanded(template, &scratch_text, &exec_root_text);
            let program = exec_root.join(expand(&command.argv[0]));
            assert_eq!(
                command.resolve_program,
                resolves_launcher(tool_id),
                "{label} resolves its program"
            );
            let spawned_program = if command.resolve_program {
                std::fs::canonicalize(&program).unwrap_or_else(|_| program.clone())
            } else {
                program.clone()
            };
            let planned_argv = planned_argv(command, case, &spawned_program, &expand);
            let spawned_argv: Vec<String> = argv.iter().map(|arg| text_of(arg)).collect();
            assert_eq!(spawned_argv, planned_argv, "{label} argv");
            let mut planned_env: Vec<(String, String)> = command
                .env
                .iter()
                .map(|pair| (pair.0.clone(), expand(&pair.1)))
                .chain(
                    launcher::runfiles_env(command.runfiles, &program)
                        .iter()
                        .map(|pair| (text_of(&pair.0), text_of(&pair.1))),
                )
                .collect();
            let mut spawned_env: Vec<(String, String)> = env
                .iter()
                .map(|pair| (text_of(&pair.0), text_of(&pair.1)))
                .filter(|pair| {
                    !command
                        .inherit
                        .iter()
                        .any(|key| key.eq_ignore_ascii_case(&pair.0))
                })
                .collect();
            assert_wrappers(
                &label,
                command,
                case,
                root.path(),
                &exec_root,
                &mut spawned_env,
            );
            assert_made(&label, case, command, &expand);
            let planned_all = planned_env.clone();
            drop_short_tmp(tool_id, &label, command, &mut spawned_env, &mut planned_env);
            planned_env.sort();
            spawned_env.sort();
            assert_eq!(spawned_env, planned_env, "{label} env");
            let found = planned_all
                .iter()
                .find(|pair| pair.0 == case.key)
                .unwrap_or_else(|| panic!("{label} spawns with {}", case.key));
            if let Some(path) = runfiles.as_ref() {
                assert_eq!(found.1, text_of(path.as_os_str()), "{label} runfiles");
            }
        }
    }
}

fn placeholder_path(rel: &str) -> String {
    text_of(staged_path(Path::new(SCRATCH), rel).as_os_str())
}

fn placeholder_joined(rel: &str) -> String {
    text_of(Path::new(SCRATCH).join(rel).as_os_str())
}

#[test]
fn split_commands_name_the_dirs_and_files_their_tools_need() {
    let root = dx_test_scratch::tempdir("split-made");
    let mut by_tool: Vec<(&str, Command)> = Vec::new();
    for case in all_cases()
        .filter(|case| matches!(case.tool_id, "latexindent" | "phpstan"))
        .filter(|case| case.config.is_none())
    {
        let (tool, _) = case_tool(case, root.path());
        by_tool.push((
            case.tool_id,
            planned_check(case.tool_id, tool, case.capability, case.file, Vec::new()),
        ));
    }
    let made = |tool: &str| -> &Command {
        &by_tool
            .iter()
            .find(|pair| pair.0 == tool)
            .expect("planned")
            .1
    };
    let latex = made("latexindent");
    assert!(
        latex
            .make_dirs
            .contains(&placeholder_path(".dx-latexindent")),
        "{latex:?}"
    );
    assert!(
        latex
            .make_dirs
            .contains(&placeholder_joined("dx-latexindent/home")),
        "{latex:?}"
    );
    let php = made("phpstan");
    assert!(
        php.make_dirs.contains(&placeholder_path(".dx-phpstan/tmp")),
        "{php:?}"
    );
    let Some(config) = sole(&php.make_files) else {
        panic!("one generated config: {php:?}");
    };
    assert_eq!(config.0, placeholder_path(".dx-phpstan/dx.neon"));
    assert!(
        config.1.contains(&format!(
            "tmpDir: '{}'",
            placeholder_path(".dx-phpstan/tmp")
        )),
        "{}",
        config.1
    );
}

#[test]
fn staged_dependencies_reach_the_spawn_of_sorbet_and_phpstan() {
    let _serial = dx_testing::serial();
    let root = dx_test_scratch::tempdir("split-deps");
    let staged = vec![
        ("dx-sorbet/dep/b/B.rb".to_owned(), "exec/b".to_owned()),
        ("dx-sorbet/dep/a/A.rbi".to_owned(), "exec/a".to_owned()),
    ];
    let case = all_cases()
        .find(|case| case.tool_id == "sorbet")
        .expect("sorbet case");
    let (tool, _) = case_tool(case, root.path());
    let command = planned_check("sorbet", tool, case.capability, case.file, staged.clone());
    let want: Vec<String> = vec![
        FILES.to_owned(),
        placeholder_joined("dx-sorbet/dep/a/A.rbi"),
        placeholder_joined("dx-sorbet/dep/b/B.rb"),
    ];
    let tail = &command.argv[command.argv.len() - 3..];
    assert_eq!(tail, want.as_slice(), "{:?}", command.argv);
    let (mut full, _) = case_tool(case, root.path());
    full.tool_files = staged
        .iter()
        .map(|pair| (pair.0.clone(), Vec::new()))
        .collect();
    *CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner) = nothing;
    let (argv, cwd, _) = full_runner_spawn("sorbet", full, case.capability, case.file);
    let scratch: PathBuf = cwd
        .ancestors()
        .find(|dir| dir.join(&command.cwd) == cwd)
        .expect("scratch")
        .components()
        .collect();
    let scratch_text = text_of(scratch.as_os_str());
    let spawned: Vec<String> = argv[argv.len() - 3..]
        .iter()
        .map(|arg| text_of(arg))
        .collect();
    let planned: Vec<String> = want
        .iter()
        .map(|arg| {
            let arg = if arg == FILES {
                placeholder_path(case.file)
            } else {
                arg.clone()
            };
            expanded(&arg, &scratch_text, "")
        })
        .collect();
    assert_eq!(spawned, planned);
}

#[test]
fn bicep_plans_its_pinned_config_in_place_of_the_bound_one() {
    let root = dx_test_scratch::tempdir("split-bicep");
    let case = all_cases()
        .find(|case| case.tool_id == "bicep" && case.config.is_some())
        .expect("bicep case");
    let staged = vec![
        (
            "bicepconfig.json".to_owned(),
            "exec/bicepconfig.json".to_owned(),
        ),
        (
            "dx-bicep/home/.bicep/br/m.json".to_owned(),
            "exec/m.json".to_owned(),
        ),
    ];
    for (capability, steps) in [("format", 2usize), ("lint", 1usize)] {
        let (tool, _) = case_tool(case, root.path());
        let backend = backend_for("bicep", tool, recorded);
        let known = BTreeSet::from([case.file.to_owned()]);
        let stage = split_stage(
            &backend,
            "bicep",
            capability,
            vec![case.file.to_owned()],
            staged.clone(),
            &Surroundings {
                known: &known,
                resolves: &[],
                siblings: &[],
                sources: &[],
            },
        )
        .expect("split plan");
        assert_eq!(stage.checks.len(), steps, "{capability}");
        let pinned = format!("{SCRATCH}/bicepconfig.json");
        for step in &stage.checks {
            let Some(written) = sole(&step.command.make_files) else {
                panic!("one written config: {:?}", step.command.make_files);
            };
            assert_eq!(written.0, pinned);
            let config: serde_json::Value = serde_json::from_str(&written.1).expect("JSON");
            let cache = config["cacheRootDirectory"].as_str().expect("cache root");
            assert!(cache.starts_with(SCRATCH_JSON), "{cache}");
        }
        assert_eq!(
            stage.tool_files,
            vec![staged[1].clone()],
            "{capability} drops the bound config"
        );
    }
}

#[test]
fn a_root_editorconfig_is_planned_for_the_check_and_the_fix() {
    let root = dx_test_scratch::tempdir("split-editorconfig");
    let bound = "core/quality/configs/shfmt/config.editorconfig".to_owned();
    for (tool_id, config_rel, expected) in [
        (
            "fantomas",
            None,
            "root = true\n\n[*.{fs,fsi,fsx}]\nend_of_line = lf\n",
        ),
        (
            "shfmt",
            Some(bound.clone()),
            "root = true\n\n[*]\nsimplify = true\n[*]\nindent_size = 2\n",
        ),
        ("shfmt", None, "root = true\n\n[*]\nsimplify = true\n"),
    ] {
        let case = all_cases()
            .find(|case| case.tool_id == tool_id)
            .expect("formatter case");
        let (plain, _) = case_tool(case, root.path());
        let tool = RealTool {
            config_rel: config_rel.clone(),
            tool_files: vec![(bound.clone(), b"[*]\nindent_size = 2\n".to_vec())],
            ..plain
        };
        let backend = backend_for(tool_id, tool, recorded);
        let known = BTreeSet::from([case.file.to_owned()]);
        let stage = split_stage(
            &backend,
            tool_id,
            "format",
            vec![case.file.to_owned()],
            Vec::new(),
            &Surroundings {
                known: &known,
                resolves: &[],
                siblings: &[],
                sources: &[],
            },
        )
        .expect("split plan");
        let written = vec![(format!("{SCRATCH}/.editorconfig"), expected.to_owned())];
        assert_eq!(stage.checks.len(), 1, "{tool_id}");
        assert_eq!(stage.checks[0].command.make_files, written, "{tool_id}");
        let fix = stage.fix.expect("formatter fix");
        assert_eq!(fix.command.make_files, written, "{tool_id}");
    }
}

#[test]
fn bicep_passes_a_non_utf8_config_through_as_the_bound_file() {
    let root = dx_test_scratch::tempdir("split-bicep-bytes");
    let case = all_cases()
        .find(|case| case.tool_id == "bicep" && case.config.is_some())
        .expect("bicep case");
    let (plain, _) = case_tool(case, root.path());
    let tool = RealTool {
        tool_files: vec![("bicepconfig.json".to_owned(), vec![0xff, 0xfe, b'{', b'}'])],
        ..plain
    };
    let staged = vec![(
        "bicepconfig.json".to_owned(),
        "exec/bicepconfig.json".to_owned(),
    )];
    let backend = backend_for("bicep", tool, recorded);
    let known = BTreeSet::from([case.file.to_owned()]);
    let stage = split_stage(
        &backend,
        "bicep",
        "lint",
        vec![case.file.to_owned()],
        staged.clone(),
        &Surroundings {
            known: &known,
            resolves: &[],
            siblings: &[],
            sources: &[],
        },
    )
    .expect("split plan");
    for step in &stage.checks {
        assert!(
            step.command.make_files.is_empty(),
            "{:?}",
            step.command.make_files
        );
    }
    assert_eq!(stage.tool_files, staged);
}

#[test]
fn buildifier_plans_a_workspace_marker_unless_a_source_owns_it() {
    let file = "pkg/a.bzl";
    let marker = (format!("{SCRATCH}/REPO.bazel"), String::new());
    for (known, expected) in [
        (vec![file], vec![marker]),
        (vec![file, "REPO.bazel"], Vec::new()),
    ] {
        let backend = backend_for("buildifier", plain_tool(), recorded);
        let known: BTreeSet<String> = known.into_iter().map(str::to_owned).collect();
        let stage = split_stage(
            &backend,
            "buildifier",
            "lint",
            vec![file.to_owned()],
            Vec::new(),
            &Surroundings {
                known: &known,
                resolves: &[],
                siblings: &[],
                sources: &[],
            },
        )
        .expect("split plan");
        assert!(!stage.checks.is_empty(), "{known:?}");
        for step in &stage.checks {
            assert_eq!(step.command.make_files, expected, "{known:?}");
        }
    }
}
