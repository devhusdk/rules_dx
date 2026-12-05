use super::real_fix::split_fix;
use super::web::taplo_check_invocation;
use super::{
    ChildOutput, Invocation, RealBackend, RealTool, RunnerError, Scratch, cleaned, commands, exec,
    execution, fresh_scratch, launcher_env,
};
use alloc::collections::VecDeque;
use quality_exec::schema::{Command, FILES, Fix, Run, SCRATCH, Stage};
use std::ffi::{OsStr, OsString};
use std::path::Path;

/// Tools whose shards run as plan, exec and parse actions.
pub(crate) const SPLIT_TOOLS: &[&str] = &["taplo"];

/// Answers tool spawns from an exec capture, in the order exec ran them.
pub(crate) struct Replay {
    runs: VecDeque<Run>,
}

impl Replay {
    pub(crate) fn finish(&self) -> Result<(), RunnerError> {
        self.runs
            .iter()
            .find(|run| !run.optional)
            .map_or(Ok(()), |run| {
                Err(RunnerError::ToolOutput {
                    detail: format!("capture run {:?} was never parsed", run.args),
                    tool_id: String::new(),
                })
            })
    }

    pub(crate) fn new(runs: Vec<Run>) -> Self {
        Self { runs: runs.into() }
    }

    pub(crate) fn next(
        &mut self,
        tool_id: &str,
        argv: &[OsString],
        scratch_root: &Path,
    ) -> Result<ChildOutput, RunnerError> {
        let root = text(tool_id, scratch_root.as_os_str())?;
        let wanted = argv
            .iter()
            .skip(1)
            .map(|arg| tokenized(tool_id, root, arg))
            .collect::<Result<Vec<_>, _>>()?;
        while let Some(run) = self.runs.pop_front() {
            if run.args == wanted {
                return Ok(ChildOutput {
                    code: run.code,
                    stderr: quality_exec::replaced(&run.stderr, SCRATCH, root),
                    stdout: quality_exec::replaced(&run.stdout, SCRATCH, root),
                });
            }
            if !run.optional {
                return Err(execution(
                    tool_id,
                    format!(
                        "capture ran {:?} where the parser expects {wanted:?}",
                        run.args
                    ),
                ));
            }
        }
        Err(execution(
            tool_id,
            format!("capture has no run for {wanted:?}"),
        ))
    }
}

fn text<'os>(tool_id: &str, value: &'os OsStr) -> Result<&'os str, RunnerError> {
    value.to_str().ok_or_else(|| {
        execution(
            tool_id,
            format!("argument is not UTF-8: {}", value.display()),
        )
    })
}

fn tokenized(tool_id: &str, root: &str, value: &OsStr) -> Result<String, RunnerError> {
    Ok(text(tool_id, value)?.replace(root, SCRATCH))
}

fn check_invocation(
    tool_id: &str,
    tool: &RealTool,
    capability: &str,
    refs: &[&Path],
    config: Option<&Path>,
) -> Result<Invocation, RunnerError> {
    match tool_id {
        "taplo" if matches!(capability, "format" | "lint") => Ok(taplo_check_invocation(
            &tool.binary,
            capability,
            refs,
            config,
        )),
        _ => Err(execution(tool_id, format!("{tool_id} has no split plan"))),
    }
}

fn planned_command(
    tool_id: &str,
    tool: &RealTool,
    invocation: &Invocation,
    root: &str,
) -> Result<Command, RunnerError> {
    let argv = invocation
        .argv
        .iter()
        .map(|arg| tokenized(tool_id, root, arg))
        .collect::<Result<Vec<_>, _>>()?;
    let argv_limit = invocation
        .argv
        .first()
        .and_then(|program| commands::windows_argv_limit(program))
        .and_then(|limit| u64::try_from(limit).ok());
    let extra: Vec<(OsString, OsString)> = tool
        .extra_env
        .iter()
        .map(|pair| (OsString::from(&pair.0), OsString::from(&pair.1)))
        .collect();
    let mut env = Vec::new();
    for (key, value) in exec::hermetic_env(Path::new(SCRATCH), &extra, &[]) {
        env.push((
            text(tool_id, &key)?.to_owned(),
            tokenized(tool_id, root, &value)?,
        ));
    }
    let mut command = Command::default();
    command.argv = argv;
    command.argv_limit = argv_limit;
    command.cwd.clone_from(&invocation.cwd_rel);
    command.env = env;
    command.inherit = exec::WINDOWS_AMBIENT_KEYS
        .iter()
        .map(|&key| key.to_owned())
        .collect();
    Ok(command)
}

/// Builds one exec stage: the check and fix commands with `${scratch}` for the scratch root and `${files}` for the staged files.
pub(crate) fn split_stage(
    backend: &RealBackend,
    tool_id: &str,
    capability: &str,
    files: Vec<String>,
    tool_files: Vec<(String, String)>,
) -> Result<Stage, RunnerError> {
    let tool = backend.tool(tool_id)?;
    if !SPLIT_TOOLS.contains(&tool_id)
        || !tool.path_tools.is_empty()
        || !tool.search_paths.is_empty()
        || !tool.upstream_diagnostics.is_empty()
        || !launcher_env(tool_id, &tool.binary).is_empty()
    {
        return Err(execution(tool_id, format!("{tool_id} has no split plan")));
    }
    let scratch = fresh_scratch(&backend.scratch_parent, tool_id)?;
    let built = split_stage_in(
        backend, &scratch, tool_id, tool, capability, files, tool_files,
    );
    cleaned(tool_id, scratch, ())?;
    built
}

fn split_stage_in(
    backend: &RealBackend,
    scratch: &Scratch,
    tool_id: &str,
    tool: &RealTool,
    capability: &str,
    files: Vec<String>,
    tool_files: Vec<(String, String)>,
) -> Result<Stage, RunnerError> {
    let root = text(tool_id, scratch.root().as_os_str())?;
    let config = backend.config_abs(tool_id, tool, scratch)?;
    let refs = [Path::new(FILES)];
    let check = check_invocation(tool_id, tool, capability, &refs, config.as_deref())?;
    let fix = match split_fix(backend, tool_id, tool, capability, &refs, scratch)? {
        Some(planned) => {
            let mut fix = Fix::default();
            fix.accept = planned.accept;
            fix.batch_budget = u64::try_from(planned.batch_budget).unwrap_or(u64::MAX);
            fix.command = planned_command(tool_id, tool, &planned.invocation, root)?;
            Some(fix)
        }
        None => None,
    };
    let mut stage = Stage::default();
    stage.check = planned_command(tool_id, tool, &check, root)?;
    stage.files = files;
    stage.fix = fix;
    stage.per_file_on_failure = capability == "format";
    tool_id.clone_into(&mut stage.tool);
    stage.tool_files = tool_files;
    Ok(stage)
}
