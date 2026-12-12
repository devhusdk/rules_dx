use super::case_tools::case_tool;
use super::recording::{recorded, text_of};
use super::{Around, CLEAN_RUN, Case, SPAWNED, Spawn2, Spawned, all_cases};
use crate::FileInput;
use crate::real::RealTool;
use crate::real::Surroundings;
use crate::real::explicit_steps::staged_path;
use crate::real::real_fixtures::backend_for;
use crate::real::real_fixtures::plain_tool;
use crate::real::real_fixtures::single;
use crate::real::split_stage;
use crate::real::tool_env;
use alloc::collections::BTreeMap;
use alloc::collections::BTreeSet;
use dx_path_core::host::Os;
use quality_exec::expanded;
use quality_exec::schema::FILES;
use quality_exec::scratch::Scratch;
use std::ffi::OsString;
use std::path::Path;
use std::path::PathBuf;
use std::sync::PoisonError;

fn widened_parity(
    case: &Case,
    make: &dyn Fn() -> RealTool,
    around: &Around<'_>,
) -> (Vec<Spawn2>, Vec<Spawn2>) {
    let _serial = dx_testing::serial();
    let tool = make();
    let tool_id = case.tool_id;
    let named = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|pair| (pair.0.to_owned(), pair.1.to_owned()))
            .collect()
    };
    *CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner) = case.clean_run;
    let binary = tool.binary.clone();
    let backend = backend_for(tool_id, make(), recorded);
    let _unused = backend
        .diagnose_with_resolve(
            tool_id,
            case.capability,
            &single(case.file, around.text),
            &named(around.siblings),
            &named(around.resolves),
        )
        .expect("clean check");
    let mut recorded_spawns = SPAWNED.lock().unwrap_or_else(PoisonError::into_inner);
    let (spawns, rest): (Vec<Spawned>, Vec<Spawned>) = recorded_spawns
        .drain(..)
        .partition(|run| Path::new(&run.0[0]).ends_with(&binary));
    *recorded_spawns = rest;
    drop(recorded_spawns);
    let ran = spawn_rows(&spawns);
    let listed = |pairs: &[(&str, &str)]| -> Vec<String> {
        pairs.iter().map(|pair| pair.0.to_owned()).collect()
    };
    let (resolves, siblings) = (listed(around.resolves), listed(around.siblings));
    let known: BTreeSet<String> = resolves
        .iter()
        .chain(&siblings)
        .cloned()
        .chain([case.file.to_owned()])
        .collect();
    let staged = tool
        .tool_files
        .iter()
        .map(|pair| (pair.0.clone(), pair.0.clone()))
        .collect();
    let planned = split_stage(
        &backend_for(tool_id, make(), recorded),
        tool_id,
        case.capability,
        vec![case.file.to_owned()],
        staged,
        &Surroundings {
            known: &known,
            resolves: &resolves,
            siblings: &siblings,
            sources: &[FileInput {
                bytes: around.text.as_bytes().to_vec(),
                path: case.file.to_owned(),
            }],
        },
    )
    .expect("split plan");
    let exec_root_text = text_of(std::env::current_dir().expect("exec root").as_os_str());
    let expected = planned
        .checks
        .iter()
        .zip(&ran)
        .map(|(step, run)| {
            let cwd = &run.1;
            let scratch: PathBuf = cwd
                .ancestors()
                .find(|dir| dir.join(&step.command.cwd) == *cwd)
                .expect("cwd under the scratch root")
                .components()
                .collect();
            let scratch_text = text_of(scratch.as_os_str());
            let argv = step
                .command
                .argv
                .iter()
                .skip(1)
                .map(|arg| {
                    if arg == FILES {
                        text_of(staged_path(&scratch, case.file).as_os_str())
                    } else {
                        expanded(arg, &scratch_text, &exec_root_text)
                    }
                })
                .collect();
            (argv, cwd.clone())
        })
        .collect();
    assert_eq!(
        planned.checks.len(),
        ran.len(),
        "{tool_id} spawns one per step"
    );
    (ran, expected)
}

fn spawn_rows(spawns: &[Spawned]) -> Vec<Spawn2> {
    spawns
        .iter()
        .map(|row| {
            (
                row.0.iter().map(|arg| text_of(arg)).collect(),
                row.1.clone(),
            )
        })
        .collect()
}

fn without_program(spawns: Vec<Spawn2>) -> Vec<Spawn2> {
    spawns
        .into_iter()
        .map(|(argv, cwd)| (argv.into_iter().skip(1).collect(), cwd))
        .collect()
}

fn widened_case(tool_id: &str) -> &'static Case {
    all_cases()
        .find(|case| case.tool_id == tool_id && case.capability != "format")
        .expect("case")
}

#[test]
fn the_plan_and_the_full_runner_agree_on_taplo_stand_ins() {
    let case = widened_case("taplo");
    let root = dx_test_scratch::tempdir("split-widened");
    let schemas = br#"{"schemas":[{"schema":"s.json","url":"https://example.com/s.json"}]}"#;
    let make = || RealTool {
        tool_files: vec![
            ("dx-taplo-schemas/schemas.json".to_owned(), schemas.to_vec()),
            ("dx-taplo-schemas/s.json".to_owned(), b"{}".to_vec()),
        ],
        ..case_tool(case, root.path()).0
    };
    let around = Around {
        resolves: &[],
        siblings: &[],
        text: "#:schema https://example.com/s.json\na = 1\n",
    };
    let (ran, expected) = widened_parity(case, &make, &around);
    assert_eq!(without_program(ran.clone()), expected);
    assert!(
        ran.iter().any(|row| {
            let argv = &row.0;
            argv.iter()
                .any(|arg| arg.contains("dx-taplo-schemas") && arg.starts_with("file://"))
        }),
        "the stand-in is pinned: {ran:?}"
    );
}

#[test]
fn the_plan_and_the_full_runner_agree_on_cue_module_roots_from_resolves() {
    let case = widened_case("cue");
    let root = dx_test_scratch::tempdir("split-widened");
    let make = || case_tool(case, root.path()).0;
    let around = Around {
        resolves: &[("cue.mod/module.cue", "module: \"example.test\"\n")],
        siblings: &[],
        text: "package schema\n",
    };
    let (ran, expected) = widened_parity(case, &make, &around);
    assert_eq!(without_program(ran), expected);
    let bare = Around {
        resolves: &[],
        ..around
    };
    let (alone, _) = widened_parity(case, &make, &bare);
    assert_ne!(
        without_program(alone).first().map(|run| run.0.clone()),
        expected.first().map(|run| run.0.clone()),
        "the resolves decide the vet target"
    );
}

#[test]
fn the_plan_and_the_full_runner_agree_on_markdown_siblings() {
    let case = widened_case("markdown_check");
    let root = dx_test_scratch::tempdir("split-widened");
    let make = || case_tool(case, root.path()).0;
    let around = Around {
        resolves: &[],
        siblings: &[("docs/b.md", "# b\n")],
        text: "# a\n",
    };
    let (ran, expected) = widened_parity(case, &make, &around);
    assert_eq!(without_program(ran.clone()), expected);
    assert!(
        !ran.iter()
            .any(|row| row.0.iter().any(|arg| arg.contains("b.md"))),
        "the checker takes no siblings: {ran:?}"
    );
}

#[test]
fn staged_paths_join_one_component_at_a_time_as_the_scratch_does() {
    let (_parent, scratch) = dx_adapter_scratch();
    let placed = scratch
        .resolve(Path::new("lib/deep/a.ex"))
        .expect("resolve");
    assert_eq!(staged_path(scratch.root(), "lib/deep/a.ex"), placed);
    assert_eq!(
        staged_path(Path::new(""), "lib/deep/a.ex"),
        Path::new("lib").join("deep").join("a.ex"),
    );
}

fn dx_adapter_scratch() -> (dx_test_scratch::TempDir, Scratch) {
    let parent = dx_test_scratch::tempdir("adapter_scratch");
    let scratch = Scratch::create(parent.path()).expect("scratch");
    (parent, scratch)
}

#[test]
fn windows_only_env_rows_apply_only_when_planning_for_windows() {
    let planned = |os: Os| {
        let mut env = Vec::new();
        let made = tool_env::plan("latexindent", &plain_tool(), None, &mut env, os)
            .expect("tool env plan");
        (env, made)
    };
    let lc_all = |env: &[(OsString, OsString)]| {
        env.iter()
            .find(|pair| pair.0 == "LC_ALL")
            .map(|pair| text_of(&pair.1))
    };
    let (windows_env, windows_made) = planned(Os::Windows);
    assert_eq!(lc_all(&windows_env).as_deref(), Some("C"));
    assert!(
        windows_made
            .dirs
            .iter()
            .any(|dir| dir.ends_with("dx-latexindent-par"))
    );
    let (other_env, other_made) = planned(Os::Linux);
    assert_eq!(lc_all(&other_env), None);
    assert!(
        other_made
            .dirs
            .iter()
            .all(|dir| !dir.ends_with("dx-latexindent-par"))
    );
}
