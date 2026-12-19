use super::{CLEAN_RUN, CONFIGS, DIRS, SPAWNED, Spawned, WRAPPERS};
use crate::FileInput;
use crate::real::RealTool;
use crate::real::Surroundings;
use crate::real::real_fixtures::backend_for;
use crate::real::real_fixtures::single;
use crate::real::split_stage;
use alloc::collections::BTreeSet;
use quality_commands::exec::ChildOutput;
use quality_exec::schema::Command;
use quality_exec::wrapper;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::PoisonError;

pub(super) fn recorded(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let (stdout, stderr) = (*CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner))(argv);
    let tools_dir = env
        .iter()
        .find(|pair| pair.0 == "PATH")
        .map(|pair| PathBuf::from(&pair.1))
        .filter(|dir| dir.ends_with(wrapper::PATH_TOOLS_DIR));
    if let Some(dir) = tools_dir {
        let mut files: Vec<(String, String)> = std::fs::read_dir(&dir)?
            .map(|entry| {
                let path = entry.expect("wrapper entry").path();
                (
                    text_of(path.file_name().expect("name")),
                    std::fs::read_to_string(&path).expect("wrapper"),
                )
            })
            .collect();
        files.sort();
        *WRAPPERS.lock().unwrap_or_else(PoisonError::into_inner) = files;
    }
    let scratch_root = cwd
        .ancestors()
        .find(|dir| {
            dir.file_name()
                .is_some_and(|name| text_of(name).starts_with("dx-scratch-"))
        })
        .map(Path::to_path_buf);
    if let Some(root) = scratch_root {
        let dirs = directories(&root);
        let configs: Vec<(PathBuf, String)> = dirs
            .iter()
            .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
            .map(|entry| entry.path())
            .filter_map(|path| std::fs::read_to_string(&path).ok().map(|text| (path, text)))
            .collect();
        let named = env
            .iter()
            .map(|pair| PathBuf::from(&pair.1))
            .filter(|path| path.is_dir());
        *DIRS.lock().unwrap_or_else(PoisonError::into_inner) =
            dirs.into_iter().chain(named).collect();
        *CONFIGS.lock().unwrap_or_else(PoisonError::into_inner) = configs;
    }
    if let Some(report) = argv
        .iter()
        .position(|arg| {
            arg == "-ordjsonl" || (arg == "--report" && argv.iter().any(|item| item == "--scratch"))
        })
        .and_then(|at| argv.get(at.saturating_add(1)))
    {
        std::fs::write(report, "")?;
    }
    if let Some(report) = argv
        .iter()
        .find_map(|arg| arg.to_str()?.strip_prefix("--check_out_path="))
    {
        std::fs::write(report, "[]")?;
    }
    SPAWNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((argv.to_vec(), cwd.to_owned(), env.to_vec()));
    Ok(ChildOutput {
        code: Some(0),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

fn directories(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![root.to_path_buf()];
    let mut next = 0;
    while let Some(dir) = found.get(next).cloned() {
        next = next.saturating_add(1);
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                found.push(entry.path());
            }
        }
    }
    found
}

fn case_text(tool_id: &str) -> &'static str {
    match tool_id {
        "cfn_lint" => "Resources:\n  Topic:\n    Type: AWS::SNS::Topic\n",
        "cue" => "package schema\n",
        "redocly" => "openapi: 3.0.0\n",
        "pkl" => "x = 1\n",
        "taplo" => "a = 1\n",
        "kubeconform" => "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: a\n",
        "sqlfluff" => "SELECT 1\n",
        _ => "",
    }
}

pub(super) fn case_config(tool_id: &str) -> &'static [u8] {
    match tool_id {
        "kubeconform" => br#"{"kubernetes_version":"1.31.0","core_dir":"k.kubeconform/core","crd_dir":"k.kubeconform/crd"}"#,
        "sqlfluff" => b"[sqlfluff]\nmax_line_length = 120\n",
        _ => b"{}\n",
    }
}

fn case_sources(tool_id: &str, file: &str) -> Vec<FileInput> {
    vec![FileInput {
        bytes: case_text(tool_id).as_bytes().to_vec(),
        path: file.to_owned(),
    }]
}

pub(super) fn full_runner_spawns(
    tool_id: &str,
    tool: RealTool,
    capability: &str,
    file: &str,
) -> Vec<Spawned> {
    let mut programs = vec![tool.binary.clone()];
    programs.extend(
        tool.path_tools
            .iter()
            .filter(|helper| matches!(helper.name.as_str(), "terraform_preflight" | "bicep"))
            .map(|helper| helper.binary.clone()),
    );
    let backend = backend_for(tool_id, tool, recorded);
    let _unused = backend
        .diagnose(tool_id, capability, &single(file, case_text(tool_id)))
        .expect("clean check");
    let mut spawned = SPAWNED.lock().unwrap_or_else(PoisonError::into_inner);
    let (own, rest): (Vec<Spawned>, Vec<Spawned>) = spawned.drain(..).partition(|run| {
        programs
            .iter()
            .any(|binary| Path::new(&run.0[0]).ends_with(binary))
    });
    *spawned = rest;
    assert!(!own.is_empty(), "the full runner spawned {tool_id}");
    own
}

pub(super) fn full_runner_spawn(
    tool_id: &str,
    tool: RealTool,
    capability: &str,
    file: &str,
) -> Spawned {
    let [only]: [Spawned; 1] = full_runner_spawns(tool_id, tool, capability, file)
        .try_into()
        .expect("one spawn");
    only
}

pub(super) fn planned_steps(
    tool_id: &str,
    tool: RealTool,
    capability: &str,
    file: &str,
    staged: Vec<(String, String)>,
) -> Vec<Command> {
    let with_tool_files: Vec<(String, String)> = staged
        .into_iter()
        .chain(
            tool.tool_files
                .iter()
                .map(|pair| (pair.0.clone(), pair.0.clone())),
        )
        .collect();
    let backend = backend_for(tool_id, tool, recorded);
    let known = BTreeSet::from([file.to_owned()]);
    split_stage(
        &backend,
        tool_id,
        capability,
        vec![file.to_owned()],
        with_tool_files,
        &Surroundings {
            known: &known,
            resolves: &[],
            siblings: &[],
            sources: &case_sources(tool_id, file),
        },
    )
    .expect("split plan")
    .checks
    .into_iter()
    .map(|step| step.command)
    .collect()
}

pub(super) fn planned_check(
    tool_id: &str,
    tool: RealTool,
    capability: &str,
    file: &str,
    staged: Vec<(String, String)>,
) -> Command {
    let [only]: [Command; 1] = planned_steps(tool_id, tool, capability, file, staged)
        .try_into()
        .expect("one check step");
    only
}

pub(super) fn text_of(value: &OsStr) -> String {
    value.to_str().expect("UTF-8").to_owned()
}
