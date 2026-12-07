use super::explicit_steps::{self, Explicit, Surroundings};
use super::read_sources;
use super::real_fix::{FixFiles, split_fix};
use super::{
    BICEP_CONFIG_REL, ChildOutput, Invocation, RealBackend, RealTool, RunnerError, Scratch,
    cleaned, commands, exec, execution, fresh_scratch, scripting, staging, tool_env,
};
use alloc::collections::{BTreeSet, VecDeque};
use quality_exec::Root;
use quality_exec::schema::{
    Command, FILE_DIRS, FILES, Fix, FixGroup, PathTool, Run, SCRATCH, SCRATCH_JSON, Stage, Step,
};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

/// The typecheckers whose rows build the spawn; every other typechecker only parses upstream diagnostics.
const SPAWNING_TYPECHECKERS: &[&str] = &[
    "avro_tools",
    "buf",
    "capnp",
    "container_structure_test",
    "cue",
    "dart",
    "dialyzer",
    "flatc",
    "graphql_eslint",
    "jet",
    "luals",
    "opa",
    "phpstan",
    "pkl",
    "qmllint",
    "sorbet",
    "taplo",
    "terraform",
    "thrift",
    "ty",
];

/// What a split check row builds its invocation from: `refs` stands for the files of one spawn and `dirs` for their parent directories.
pub(super) struct CheckInput<'input> {
    pub capability: &'input str,
    pub config: Option<&'input Path>,
    pub dirs: &'input str,
    pub documents: &'input [String],
    pub refs: &'input [&'input Path],
    pub scratch: &'input Scratch,
    pub scratch_root: &'input Path,
    pub staged: &'input [&'input str],
    pub tool: &'input RealTool,
}

pub(super) type CheckInvocation = fn(&CheckInput<'_>) -> Result<Invocation, RunnerError>;

/// One tool the split engine plans; a row without an invocation spawns nothing and its parser reads upstream diagnostics.
pub(super) struct SplitCheck {
    pub each_file: bool,
    pub id: &'static str,
    pub invocation: Option<CheckInvocation>,
    pub per_file_on_failure: fn(&str) -> bool,
}

/// Answers tool spawns from an exec capture, in the order exec ran them.
pub(crate) struct Replay {
    runs: VecDeque<Run>,
}

struct Planned<'plan> {
    capability: &'plan str,
    check: &'plan SplitCheck,
    known: &'plan BTreeSet<String>,
    tool: &'plan RealTool,
}

impl Replay {
    /// Splits `files` into the batches exec checked, read from the captured runs still to come, so the parser spawns what exec ran.
    pub(crate) fn batches<'path>(
        &self,
        tool_id: &str,
        scratch_root: &Path,
        files: &[&'path Path],
    ) -> Result<Vec<Vec<&'path Path>>, RunnerError> {
        let root = text(tool_id, scratch_root.as_os_str())?;
        let mut runs = self.runs.iter().filter(|run| !run.optional);
        let mut rest = files;
        let mut batches = Vec::new();
        while !rest.is_empty() {
            let run = runs.next().ok_or_else(|| {
                execution(
                    tool_id,
                    "capture has no run for the remaining files".to_owned(),
                )
            })?;
            let mut taken = 0usize;
            for file in rest {
                if !run
                    .args
                    .contains(&tokenized(tool_id, root, file.as_os_str())?)
                {
                    break;
                }
                taken = taken.saturating_add(1);
            }
            let (batch, tail) = rest
                .split_at_checked(taken)
                .filter(|_| taken > 0)
                .ok_or_else(|| {
                    execution(
                        tool_id,
                        format!("capture run {:?} checks none of the next files", run.args),
                    )
                })?;
            batches.push(batch.to_vec());
            rest = tail;
        }
        if batches.is_empty() {
            batches.push(Vec::new());
        }
        Ok(batches)
    }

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
                let cwd = env::current_dir()
                    .map_err(|err| execution(tool_id, format!("exec root: {err}")))?;
                let roots = [
                    Root::scratch(root),
                    Root::execroot(text(tool_id, cwd.as_os_str())?),
                    Root::short_tmp(root),
                ];
                restore_files(tool_id, &run, &roots)?;
                return Ok(ChildOutput {
                    code: run.code,
                    stderr: quality_exec::detokenized(&run.stderr, &roots),
                    stdout: quality_exec::detokenized(&run.stdout, &roots),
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

pub(super) fn required_config<'input>(
    input: &CheckInput<'input>,
    tool_id: &str,
) -> Result<&'input Path, RunnerError> {
    input
        .config
        .ok_or_else(|| execution(tool_id, format!("{tool_id} needs a config path")))
}

/// Writes the files exec captured beside a run where the spawn left them, so the parser reads them as the full runner does.
fn restore_files(tool_id: &str, run: &Run, roots: &[Root<'_>]) -> Result<(), RunnerError> {
    for (path, bytes) in &run.files {
        let target = PathBuf::from(
            String::from_utf8_lossy(&quality_exec::detokenized(path.as_bytes(), roots))
                .into_owned(),
        );
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| execution(tool_id, format!("create {}: {err}", parent.display())))?;
        }
        fs::write(&target, quality_exec::detokenized(bytes, roots))
            .map_err(|err| execution(tool_id, format!("restore {}: {err}", target.display())))?;
    }
    Ok(())
}

pub(super) fn all_split_checks() -> impl Iterator<Item = &'static SplitCheck> {
    super::config_tools::SPLIT_CHECKS
        .iter()
        .chain(super::cmakelint::SPLIT_CHECKS.iter())
        .chain(super::delegated::SPLIT_CHECKS.iter())
        .chain(super::jvm::SPLIT_CHECKS.iter())
        .chain(super::native::SPLIT_CHECKS.iter())
        .chain(super::python::SPLIT_CHECKS.iter())
        .chain(super::scripting::SPLIT_CHECKS.iter())
        .chain(super::single_run::SPLIT_CHECKS.iter())
        .chain(super::web::SPLIT_CHECKS.iter())
        .chain(core::iter::once(&super::rustfmt::SPLIT))
        .chain(core::iter::once(&super::bicep::SPLIT))
        .chain(core::iter::once(&super::cfn_lint::SPLIT))
        .chain(core::iter::once(&super::kubeconform::SPLIT))
        .chain(explicit_steps::SPLIT_CHECKS.iter())
}

/// Whether the check spawns a command: a row without an invocation, or a tool that carries upstream diagnostics, only parses them.
fn spawns_check(check: &SplitCheck, tool: &RealTool) -> bool {
    check.invocation.is_some() && tool.upstream_diagnostics.is_empty()
}

fn split_check(tool_id: &str, capability: &str) -> Result<&'static SplitCheck, RunnerError> {
    all_split_checks()
        .find(|check| {
            check.id == tool_id
                && (matches!(capability, "format" | "lint")
                    || (capability == "typecheck"
                        && (check.invocation.is_none()
                            || SPAWNING_TYPECHECKERS.contains(&tool_id))))
        })
        .ok_or_else(|| execution(tool_id, format!("{tool_id} has no split plan")))
}

fn text<'os>(tool_id: &str, value: &'os OsStr) -> Result<&'os str, RunnerError> {
    value.to_str().ok_or_else(|| {
        execution(
            tool_id,
            format!("argument is not UTF-8: {}", value.display()),
        )
    })
}

pub(super) fn tokenized(tool_id: &str, root: &str, value: &OsStr) -> Result<String, RunnerError> {
    Ok(text(tool_id, value)?.replace(root, SCRATCH))
}

/// The wrappers that put each path tool on `PATH` under its own name, with the runfiles its launcher reads.
///
/// pkl-lsp names its companions by path in its argv, so it gets no wrappers.
fn planned_path_tools(tool_id: &str, tool: &RealTool) -> Result<Vec<PathTool>, RunnerError> {
    if tool_id == "pkl_lsp" {
        return Ok(Vec::new());
    }
    tool.path_tools
        .iter()
        .map(|helper| {
            let mut planned = PathTool::default();
            planned.args.clone_from(&helper.args);
            planned.binary = text(tool_id, helper.binary.as_os_str())?.to_owned();
            planned.name.clone_from(&helper.name);
            planned.runfiles = tool_env::runfiles(&helper.name);
            Ok(planned)
        })
        .collect()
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
    let mut planned = exec::hermetic_env(Path::new(SCRATCH), &extra, &[]);
    let made = tool_env::plan(
        tool_id,
        tool,
        invocation.argv.first().map(Path::new),
        &mut planned,
    )?;
    let mut env = Vec::new();
    for (key, value) in planned {
        env.push((
            text(tool_id, &key)?.to_owned(),
            tokenized(tool_id, root, &value)?,
        ));
    }
    let mut command = Command::default();
    command.path_tools = planned_path_tools(tool_id, tool)?;
    command.argv = argv;
    command.argv_limit = argv_limit;
    command.cwd.clone_from(&invocation.cwd_rel);
    command.env = env;
    command.make_dirs = made.dirs;
    command.make_files = made.files;
    command.runfiles = tool_env::runfiles(tool_id);
    command.short_tmp = tool_env::short_tmp(tool_id);
    command.scrub = tool_env::scrub(tool_id);
    command.resolve_program = super::resolves_launcher(tool_id);
    command.resolve_args = tool_env::resolved_args(tool_id, tool);
    command.inherit = exec::WINDOWS_AMBIENT_KEYS
        .iter()
        .map(|&key| key.to_owned())
        .collect();
    Ok(command)
}

/// Builds one exec stage: the check and fix commands with `${scratch}` for the scratch root and `${files}` for the staged files.
///
/// `around.known` holds every workspace path the shard stages, so a fixer finds empty files where it expects the ones it does not rewrite.
pub(crate) fn split_stage(
    backend: &RealBackend,
    tool_id: &str,
    capability: &str,
    files: Vec<String>,
    tool_files: Vec<(String, String)>,
    around: &Surroundings<'_>,
) -> Result<Stage, RunnerError> {
    let tool = backend.tool(tool_id)?;
    let check = split_check(tool_id, capability)?;
    if spawns_check(check, tool)
        && !tool.search_paths.is_empty()
        && !super::reads_search_paths(tool_id)
    {
        return Err(execution(tool_id, format!("{tool_id} has no split plan")));
    }
    let scratch = fresh_scratch(&backend.scratch_parent, tool_id)?;
    let planned = Planned {
        capability,
        check,
        known: around.known,
        tool,
    };
    let built = split_stage_in(backend, &scratch, &planned, files, tool_files, around);
    cleaned(tool_id, scratch, ())?;
    built
}

/// What the check's own invocation reads that exec must make first, beyond what the tool's env rows make.
fn made_by_check(
    tool_id: &str,
    input: &CheckInput<'_>,
    root: &str,
) -> Result<tool_env::Made, RunnerError> {
    let mut made = tool_env::Made::default();
    if tool_id == "tombi" {
        let report = super::web::tombi_report(input.scratch_root);
        if let Some(dir) = report.parent() {
            made.dirs.push(tokenized(tool_id, root, dir.as_os_str())?);
        }
        made.outputs
            .push(tokenized(tool_id, root, report.as_os_str())?);
    }
    if tool_id == "detekt" {
        let report = super::jvm::detekt_report(input.scratch_root);
        if let Some(dir) = report.parent() {
            made.dirs.push(tokenized(tool_id, root, dir.as_os_str())?);
        }
        made.outputs
            .push(tokenized(tool_id, root, report.as_os_str())?);
    }
    if tool_id == "cfn_lint" && input.config.is_none() {
        made.files.push((
            tokenized(
                tool_id,
                root,
                input
                    .scratch_root
                    .join(super::cfn_lint::EMPTY_CONFIG_REL)
                    .as_os_str(),
            )?,
            String::new(),
        ));
    }
    if tool_id == "kubeconform" {
        let docs = input.scratch_root.join(super::kubeconform::DOCS_REL);
        for (at, text) in input.documents.iter().enumerate() {
            made.files.push((
                tokenized(tool_id, root, docs.join(format!("{at}.yaml")).as_os_str())?,
                text.clone(),
            ));
        }
    }
    if tool_id == "cmakelint"
        && let Some((path, body)) = super::cmakelint::planned_default(input)
    {
        made.files
            .push((tokenized(tool_id, root, path.as_os_str())?, body.to_owned()));
    }
    if tool_id == "phpstan" {
        let setup = scripting::phpstan_setup(
            &input.tool.binary,
            input.staged,
            input.scratch_root,
            input.config,
            input.refs,
        );
        made.dirs
            .push(tokenized(tool_id, root, setup.tmp_dir.as_os_str())?);
        made.files.push((
            tokenized(tool_id, root, setup.neon.as_os_str())?,
            tokenized(tool_id, root, OsStr::new(&setup.neon_text))?,
        ));
    }
    Ok(made)
}

/// The spawns exec runs after the row's own in every batch, in the order the full runner spawns them.
fn later_steps(tool_id: &str, input: &CheckInput<'_>) -> Result<Vec<Invocation>, RunnerError> {
    match (tool_id, input.capability) {
        ("bicep", "format") => {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution(
                    tool_id,
                    "bicep checks one file per spawn".to_owned(),
                ));
            };
            Ok(vec![commands::bicep_lint_check(&input.tool.binary, file)])
        }
        _ => Ok(Vec::new()),
    }
}

/// Config files the full runner rewrites while staging, as scratch-relative path and text, which exec writes before every spawn in place of the bound file; bytes the full runner passes through unchanged, such as non-UTF-8, stay the bound file.
fn rewritten_configs(tool_id: &str, tool: &RealTool) -> Result<Vec<(String, String)>, RunnerError> {
    if tool_id != "bicep" {
        return Ok(Vec::new());
    }
    let pinned = staging::pin_bicep_cache(
        tool.bound_config().map(<[u8]>::to_vec),
        Path::new(SCRATCH_JSON),
    );
    let Ok(text) = String::from_utf8(pinned) else {
        return Ok(Vec::new());
    };
    Ok(vec![(BICEP_CONFIG_REL.to_owned(), text)])
}

fn split_stage_in(
    backend: &RealBackend,
    scratch: &Scratch,
    planned: &Planned<'_>,
    files: Vec<String>,
    mut tool_files: Vec<(String, String)>,
    around: &Surroundings<'_>,
) -> Result<Stage, RunnerError> {
    let sources = around.sources;
    let Planned {
        capability,
        check,
        known,
        tool,
    } = *planned;
    let tool_id = check.id;
    let root = text(tool_id, scratch.root().as_os_str())?;
    let config = backend.config_abs(tool_id, tool, scratch)?;
    let refs = [Path::new(FILES)];
    let read = read_sources::facts(tool_id, files, sources)?;
    let files = read.files;
    let staged: Vec<&str> = tool_files.iter().map(|pair| pair.0.as_str()).collect();
    let input = CheckInput {
        capability,
        config: config.as_deref(),
        dirs: FILE_DIRS,
        documents: &read.documents,
        refs: &refs,
        scratch,
        scratch_root: scratch.root(),
        staged: &staged,
        tool,
    };
    let planned_steps = match check.invocation {
        Some(_)
            if spawns_check(check, tool) && explicit_steps::is_explicit(tool_id, capability) =>
        {
            explicit_steps::plan(tool_id, &input, &files, around, root)?
        }
        Some(build) if spawns_check(check, tool) && read.spawns => {
            let mut invocations = vec![build(&input)?];
            invocations.extend(later_steps(tool_id, &input)?);
            Explicit {
                invocations,
                made: made_by_check(tool_id, &input, root)?,
                ..Explicit::default()
            }
        }
        _ => Explicit::default(),
    };
    let Explicit {
        gates,
        invocations,
        made,
        rendered,
        stdout_to: captures,
        tools,
    } = planned_steps;
    let rewritten = rewritten_configs(tool_id, tool)?;
    let made_configs: Vec<(String, String)> = rewritten
        .iter()
        .map(|config| (format!("{SCRATCH}/{}", config.0), config.1.clone()))
        .collect();
    let fix_files = FixFiles {
        batch: &refs,
        dirs: Some(FILE_DIRS),
        names: &files,
        staged: Some(&staged),
    };
    let mut placeholders = Vec::new();
    let fix = match split_fix(
        backend, tool_id, tool, capability, fix_files, known, scratch,
    )? {
        Some(_) if !tool.upstream_diagnostics.is_empty() => {
            return Err(execution(tool_id, format!("{tool_id} has no split plan")));
        }
        Some(fixer) => {
            let mut fix = Fix::default();
            fix.accept = fixer.accept;
            fix.batch_budget = u64::try_from(fixer.batch_budget).unwrap_or(u64::MAX);
            fix.cell_sources = fixer.cell_sources;
            fix.crash = fixer.crash;
            fix.match_newlines = fixer.match_newlines;
            fix.outputs_only = fixer.outputs_only;
            fix.quiet_stderr = fixer.quiet_stderr;
            fix.command = planned_command(tool_id, tool, &fixer.invocation, root)?;
            fix.command.make_files.extend(made_configs.iter().cloned());
            for group in &fixer.groups {
                let mut spawn = FixGroup::default();
                spawn.command = planned_command(tool_id, tool, &group.invocation, root)?;
                if let Some(merged) = group.merged.as_ref() {
                    spawn.command.make_files.push((
                        tokenized(tool_id, root, merged.0.as_os_str())?,
                        merged.1.clone(),
                    ));
                }
                spawn.files.clone_from(&group.files);
                fix.groups.push(spawn);
            }
            if tool_id == "scalafix" {
                fix.command.make_extracts =
                    explicit_steps::scalafix_extracts(&staged, scratch.root(), root)?;
            }
            placeholders = fixer.placeholders;
            Some(fix)
        }
        None => None,
    };
    let mut stage = Stage::default();
    // An explicit command names its files itself, so one batch runs every step once.
    let explicit = explicit_steps::is_explicit(tool_id, capability);
    stage.check_budget = match (
        check.each_file,
        commands::transport_for(tool_id),
        invocations.first(),
    ) {
        _ if explicit => None,
        (true, _, _) => Some(0),
        (false, commands::ArgTransport::Batched, Some(found)) => found
            .argv
            .first()
            .map(|program| u64::try_from(commands::argv_budget(program)).unwrap_or(u64::MAX)),
        (false, commands::ArgTransport::Batched | commands::ArgTransport::Single, _) => None,
    };
    for (at, found) in invocations.iter().enumerate() {
        let gate = gates.get(at).copied().unwrap_or_default();
        let mut step = Step::default();
        let (step_tool_id, step_tool) = tools
            .get(at)
            .and_then(Option::as_ref)
            .map_or((tool_id, tool), |own| (own.0, &own.1));
        step.command = planned_command(step_tool_id, step_tool, found, root)?;
        step.rendered = rendered.get(at).cloned().flatten();
        step.if_ok = gate.if_ok;
        step.optional = gate.optional || explicit_steps::may_skip_spawns(tool_id);
        step.stdout_to = captures.get(at).cloned().flatten();
        step.command.make_dirs.extend(made.dirs.iter().cloned());
        step.command.make_files.extend(made.files.iter().cloned());
        step.command
            .make_archives
            .extend(made.archives.iter().cloned());
        step.command.make_copies.extend(made.copies.iter().cloned());
        step.command
            .make_extracts
            .extend(made.extracts.iter().cloned());
        step.command.outputs.extend(made.outputs.iter().cloned());
        step.command.make_files.extend(made_configs.iter().cloned());
        stage.checks.push(step);
    }
    stage.files = files;
    stage.fix = fix;
    stage.per_file_on_failure = (check.per_file_on_failure)(capability);
    stage.placeholders = placeholders;
    tool_id.clone_into(&mut stage.tool);
    if tool_id == "selene" {
        let target = staging::selene_std_rel(
            tool,
            known
                .iter()
                .chain(tool_files.iter().map(|pair| &pair.0))
                .map(Path::new),
        );
        tool_files.retain_mut(|pair| {
            pair.0 != staging::SELENE_STD_STAGED
                || target.is_some_and(|rel| {
                    rel.clone_into(&mut pair.0);
                    true
                })
        });
    }
    tool_files.retain(|pair| !rewritten.iter().any(|config| config.0 == pair.0));
    if stage.checks.is_empty() && stage.fix.is_none() {
        tool_files.clear();
    }
    stage.tool_files = tool_files;
    Ok(stage)
}

#[cfg(test)]
pub(crate) fn split_tool_ids() -> impl Iterator<Item = &'static str> {
    all_split_checks().map(|check| check.id)
}
