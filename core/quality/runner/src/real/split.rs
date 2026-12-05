use super::config_tools::{yamlfmt_check_invocation, zizmor_check_invocation};
use super::native::buildifier_check_invocation;
use super::python::ruff_check_invocation;
use super::real_fix::{FixFiles, split_fix};
use super::web::{taplo_check_invocation, vale_check_invocation};
use super::{
    ChildOutput, Invocation, RealBackend, RealTool, RunnerError, Scratch, cleaned, commands,
    deadnix_reports, exec, execution, fresh_scratch, launcher_env, lychee_online,
    reads_own_manifest, staging,
};
use alloc::collections::{BTreeSet, VecDeque};
use quality_exec::schema::{Command, FILE_DIRS, FILES, Fix, Run, SCRATCH, Stage};
use std::ffi::{OsStr, OsString};
use std::path::Path;

const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "actionlint",
        invocation: Some(|input| Ok(commands::actionlint_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "buildifier",
        invocation: Some(|input| Ok(buildifier_check_invocation(input.tool, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "chktex",
        invocation: Some(|input| {
            let [file] = input.refs else {
                return Err(execution("chktex", "chktex checks one file per spawn".to_owned()));
            };
            Ok(commands::chktex_check(&input.tool.binary, file))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "clang_format",
        invocation: Some(|input| {
            Ok(commands::clang_format_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "clippy",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "deadnix",
        invocation: Some(|input| {
            let (lambda_arg, lambda_pattern_names) = deadnix_reports(input.tool)?;
            Ok(commands::deadnix_check(
                &input.tool.binary,
                input.refs,
                lambda_arg,
                lambda_pattern_names,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "dscanner",
        invocation: Some(|input| {
            Ok(commands::dscanner_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "dscanner")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "gersemi",
        invocation: Some(|input| {
            Ok(commands::gersemi_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "gersemi")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "hlint",
        invocation: Some(|input| {
            Ok(commands::hlint_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "hlint")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "jsonnet_lint",
        invocation: Some(|input| Ok(commands::jsonnet_lint_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "jsonnetfmt",
        invocation: Some(|input| Ok(commands::jsonnetfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "keep_sorted",
        invocation: Some(|input| Ok(commands::keep_sorted_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "lychee",
        invocation: Some(|input| {
            Ok(commands::lychee_check(
                &input.tool.binary,
                input.refs,
                input.scratch_root,
                lychee_online(input.tool),
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "nixfmt",
        invocation: Some(|input| Ok(commands::nixfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "notebook_outputs",
        invocation: Some(|input| {
            Ok(commands::notebook_outputs_check(
                &input.tool.binary,
                input.refs,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "ormolu",
        invocation: Some(|input| Ok(commands::ormolu_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "pydoclint",
        invocation: Some(|input| {
            Ok(commands::pydoclint_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ruff",
        invocation: Some(|input| {
            Ok(ruff_check_invocation(
                input.tool,
                input.capability == "format",
                input.refs,
                input.config,
                Some(input.dirs),
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "rustfmt",
        invocation: Some(|input| {
            RealBackend::rustfmt_invocation(input.tool, input.refs, input.config, true)
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "selene",
        invocation: Some(|input| {
            Ok(commands::selene_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "shfmt",
        invocation: Some(|input| Ok(commands::shfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "stylua",
        invocation: Some(|input| {
            Ok(commands::stylua_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "taplo",
        invocation: Some(|input| {
            Ok(taplo_check_invocation(
                &input.tool.binary,
                input.capability,
                input.refs,
                input.config,
                input.scratch_root,
            ))
        }),
        per_file_on_failure: |capability| capability == "format",
    },
    SplitCheck {
        each_file: false,
        id: "typos",
        invocation: Some(|input| {
            Ok(commands::typos_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "typstyle",
        invocation: Some(|input| Ok(commands::typstyle_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "vale",
        invocation: Some(|input| vale_check_invocation(input.tool, input.refs, input.config)),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "xml_check",
        invocation: Some(|input| Ok(commands::xml_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "yamlfmt",
        invocation: Some(|input| {
            Ok(yamlfmt_check_invocation(
                input.tool,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "zizmor",
        invocation: Some(|input| {
            zizmor_check_invocation(input.tool, input.refs, input.config)
        }),
        per_file_on_failure: |_| false,
    },
];

/// What a split check row builds its invocation from: `refs` stands for the files of one spawn and `dirs` for their parent directories.
struct CheckInput<'input> {
    capability: &'input str,
    config: Option<&'input Path>,
    dirs: &'input str,
    refs: &'input [&'input Path],
    scratch_root: &'input Path,
    tool: &'input RealTool,
}

fn required_config<'input>(
    input: &CheckInput<'input>,
    tool_id: &str,
) -> Result<&'input Path, RunnerError> {
    input
        .config
        .ok_or_else(|| execution(tool_id, format!("{tool_id} needs a config path")))
}

type CheckInvocation = fn(&CheckInput<'_>) -> Result<Invocation, RunnerError>;

/// One tool the split engine plans; a row without an invocation spawns nothing and its parser reads upstream diagnostics.
struct SplitCheck {
    each_file: bool,
    id: &'static str,
    invocation: Option<CheckInvocation>,
    per_file_on_failure: fn(&str) -> bool,
}

/// Answers tool spawns from an exec capture, in the order exec ran them.
pub(crate) struct Replay {
    runs: VecDeque<Run>,
}

struct Planned<'plan> {
    capability: &'plan str,
    check: &'plan SplitCheck,
    known: &'plan BTreeSet<String>,
    runfiles: bool,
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

#[cfg(test)]
pub(crate) fn split_tool_ids() -> impl Iterator<Item = &'static str> {
    SPLIT_CHECKS.iter().map(|check| check.id)
}

fn split_check(tool_id: &str, capability: &str) -> Result<&'static SplitCheck, RunnerError> {
    SPLIT_CHECKS
        .iter()
        .find(|check| check.id == tool_id && matches!(capability, "format" | "lint"))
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

fn tokenized(tool_id: &str, root: &str, value: &OsStr) -> Result<String, RunnerError> {
    Ok(text(tool_id, value)?.replace(root, SCRATCH))
}

/// The directories that put each path tool on `PATH` under its own name, so a split stage needs no wrapper scripts.
fn path_dirs(tool_id: &str, tool: &RealTool) -> Result<Vec<String>, RunnerError> {
    let mut dirs: Vec<String> = Vec::with_capacity(tool.path_tools.len());
    for helper in &tool.path_tools {
        let named = helper
            .binary
            .file_stem()
            .is_some_and(|stem| stem == helper.name.as_str());
        if !named
            || !helper.args.is_empty()
            || !launcher_env(&helper.name, &helper.binary).is_empty()
        {
            return Err(execution(
                tool_id,
                format!("{tool_id} path tool {} has no split plan", helper.name),
            ));
        }
        let dir = text(
            tool_id,
            helper
                .binary
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .as_os_str(),
        )?
        .to_owned();
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    Ok(dirs)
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
    command.path = path_dirs(tool_id, tool)?;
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
///
/// `known` holds every workspace path the shard stages, so a fixer finds empty files where it expects the ones it does not rewrite.
pub(crate) fn split_stage(
    backend: &RealBackend,
    tool_id: &str,
    capability: &str,
    files: Vec<String>,
    tool_files: Vec<(String, String)>,
    known: &BTreeSet<String>,
) -> Result<Stage, RunnerError> {
    let tool = backend.tool(tool_id)?;
    let check = split_check(tool_id, capability)?;
    let runfiles = reads_own_manifest(tool_id);
    if !tool.search_paths.is_empty()
        || (check.invocation.is_some() && !tool.upstream_diagnostics.is_empty())
        || (!runfiles && !launcher_env(tool_id, &tool.binary).is_empty())
    {
        return Err(execution(tool_id, format!("{tool_id} has no split plan")));
    }
    let scratch = fresh_scratch(&backend.scratch_parent, tool_id)?;
    let planned = Planned {
        capability,
        check,
        known,
        runfiles,
        tool,
    };
    let built = split_stage_in(backend, &scratch, &planned, files, tool_files);
    cleaned(tool_id, scratch, ())?;
    built
}

fn split_stage_in(
    backend: &RealBackend,
    scratch: &Scratch,
    planned: &Planned<'_>,
    files: Vec<String>,
    mut tool_files: Vec<(String, String)>,
) -> Result<Stage, RunnerError> {
    let Planned {
        capability,
        check,
        known,
        runfiles,
        tool,
    } = *planned;
    let tool_id = check.id;
    let root = text(tool_id, scratch.root().as_os_str())?;
    let config = backend.config_abs(tool_id, tool, scratch)?;
    let refs = [Path::new(FILES)];
    let input = CheckInput {
        capability,
        config: config.as_deref(),
        dirs: FILE_DIRS,
        refs: &refs,
        scratch_root: scratch.root(),
        tool,
    };
    let invocation = check.invocation.map(|build| build(&input)).transpose()?;
    let fix_files = FixFiles {
        batch: &refs,
        dirs: Some(FILE_DIRS),
    };
    let mut placeholders = Vec::new();
    let fix = match split_fix(
        backend, tool_id, tool, capability, fix_files, known, scratch,
    )? {
        Some(fixer) => {
            let mut fix = Fix::default();
            fix.accept = fixer.accept;
            fix.batch_budget = u64::try_from(fixer.batch_budget).unwrap_or(u64::MAX);
            fix.cell_sources = fixer.cell_sources;
            fix.outputs_only = fixer.outputs_only;
            fix.command = planned_command(tool_id, tool, &fixer.invocation, root)?;
            fix.command.runfiles = runfiles;
            placeholders = fixer.placeholders;
            Some(fix)
        }
        None => None,
    };
    let mut stage = Stage::default();
    stage.check_budget = match (
        check.each_file,
        commands::transport_for(tool_id),
        invocation.as_ref(),
    ) {
        (true, _, _) => Some(0),
        (false, commands::ArgTransport::Batched, Some(found)) => found
            .argv
            .first()
            .map(|program| u64::try_from(commands::argv_budget(program)).unwrap_or(u64::MAX)),
        (false, commands::ArgTransport::Batched | commands::ArgTransport::Single, _) => None,
    };
    stage.check = match invocation {
        Some(found) => {
            let mut command = planned_command(tool_id, tool, &found, root)?;
            command.runfiles = runfiles;
            Some(command)
        }
        None => None,
    };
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
    stage.tool_files = tool_files;
    Ok(stage)
}
