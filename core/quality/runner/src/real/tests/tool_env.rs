use super::*;
use alloc::collections::BTreeSet;
use quality_exec::expanded;
use quality_exec::schema::{Command, FILES, SCRATCH};
use std::sync::{Mutex, PoisonError};

type Spawned = (Vec<OsString>, PathBuf, Vec<(OsString, OsString)>);

static SPAWNED: Mutex<Vec<Spawned>> = Mutex::new(Vec::new());

fn recorded(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    SPAWNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((argv.to_vec(), cwd.to_owned(), env.to_vec()));
    let json_array = argv
        .first()
        .is_some_and(|program| Path::new(program).ends_with("hadolint"));
    let confirmation = argv
        .first()
        .filter(|program| Path::new(program).ends_with("checkmake"))
        .and_then(|_| {
            argv.iter()
                .filter_map(|arg| arg.to_str())
                .find(|arg| arg.ends_with("checkmake.ini"))
        })
        .map(|arg| {
            format!(
                "Using configuration file: {:?}\n",
                arg.rsplit('=').next().unwrap_or(arg)
            )
        });
    Ok(ChildOutput {
        code: Some(0),
        stdout: if json_array {
            b"[]".to_vec()
        } else {
            Vec::new()
        },
        stderr: confirmation.unwrap_or_default().into_bytes(),
    })
}

fn tool_with(binary: &Path, config: Option<&str>) -> RealTool {
    let base = config.map_or_else(plain_tool, |rel| bound_tool(rel, b""));
    RealTool {
        binary: binary.to_owned(),
        ..base
    }
}

fn full_runner_spawn(
    tool_id: &str,
    binary: &Path,
    config: Option<&str>,
    capability: &str,
    file: &str,
) -> Spawned {
    let tool = tool_with(binary, config);
    let backend = backend_for(tool_id, tool, recorded);
    backend
        .diagnose(tool_id, capability, &single(file, ""))
        .expect("clean check");
    let mut spawned = SPAWNED.lock().unwrap_or_else(PoisonError::into_inner);
    let at = spawned
        .iter()
        .position(|run| Path::new(&run.0[0]).ends_with(binary))
        .expect("the full runner spawned the tool");
    spawned.remove(at)
}

fn planned_check(
    tool_id: &str,
    binary: &Path,
    config: Option<&str>,
    capability: &str,
    file: &str,
) -> Command {
    let tool = tool_with(binary, config);
    let backend = backend_for(tool_id, tool, recorded);
    let known = BTreeSet::from([file.to_owned()]);
    split_stage(
        &backend,
        tool_id,
        capability,
        vec![file.to_owned()],
        Vec::new(),
        &known,
    )
    .expect("split plan")
    .check
    .expect("check command")
}

fn text_of(value: &OsStr) -> String {
    value.to_str().expect("UTF-8").to_owned()
}

#[test]
fn split_commands_spawn_what_the_full_runner_spawns() {
    let exec_root = std::env::current_dir().expect("exec root");
    let exec_root_text = text_of(exec_root.as_os_str());
    for (tool_id, binary, config, capability, file, key) in [
        (
            "chktex",
            Path::new("external/texlive/bin/x86_64-linux/chktex"),
            None,
            "lint",
            "docs/a.tex",
            "TEXMFCNF",
        ),
        (
            "typstyle",
            Path::new("external/typstyle/typstyle"),
            None,
            "format",
            "docs/a.typ",
            "NO_COLOR",
        ),
        (
            "shellcheck",
            Path::new("external/shellcheck/shellcheck"),
            None,
            "lint",
            "tools/a.sh",
            "TMPDIR",
        ),
        (
            "hadolint",
            Path::new("external/hadolint/hadolint"),
            Some(".hadolint.yaml"),
            "lint",
            "docker/Dockerfile",
            "TMPDIR",
        ),
        (
            "checkmake",
            Path::new("external/checkmake/checkmake"),
            Some("checkmake.ini"),
            "lint",
            "build/Makefile",
            "TMPDIR",
        ),
    ] {
        let command = planned_check(tool_id, binary, config, capability, file);
        assert!(
            command.env.iter().any(|pair| pair.0 == key),
            "{tool_id} plans {key}"
        );
        let (argv, cwd, env) = full_runner_spawn(tool_id, binary, config, capability, file);
        let scratch: PathBuf = cwd
            .ancestors()
            .find(|dir| dir.join(&command.cwd) == cwd)
            .expect("cwd under the scratch root")
            .components()
            .collect();
        let scratch_text = text_of(scratch.as_os_str());
        let expand = |template: &str| expanded(template, &scratch_text, &exec_root_text);
        let program = exec_root.join(expand(&command.argv[0]));
        let mut planned_argv = vec![text_of(program.as_os_str())];
        for arg in command.argv.iter().skip(1) {
            if arg == FILES {
                planned_argv.push(expand(&text_of(Path::new(SCRATCH).join(file).as_os_str())));
            } else {
                planned_argv.push(expand(arg));
            }
        }
        let spawned_argv: Vec<String> = argv.iter().map(|arg| text_of(arg)).collect();
        assert_eq!(spawned_argv, planned_argv, "{tool_id} argv");
        let mut planned_env: Vec<(String, String)> = command
            .env
            .iter()
            .map(|pair| (pair.0.clone(), expand(&pair.1)))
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
        planned_env.sort();
        spawned_env.sort();
        assert_eq!(spawned_env, planned_env, "{tool_id} env");
    }
}
