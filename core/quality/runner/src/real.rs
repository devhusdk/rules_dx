mod bicep;
mod cfn_lint;
mod check;
mod cmakelint;
mod config_tools;
mod delegated;
mod explicit_steps;
mod helm;
mod jvm;
mod kubeconform;
mod native;
mod pipeline;
mod python;
mod read_sources;
mod redocly;
mod rustfmt;
mod schema;
mod scripting;
mod single_run;
mod split;
mod sqlfluff;
mod staging;
mod tool_env;
mod web;
mod weeder;

#[path = "real_fix.rs"]
mod real_fix;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;
use core::iter;
use quality_finding::common::{FileFinding, ParseError};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

use dx_path_core::host::Os;
use quality_commands::commands::{self, Invocation};
use quality_commands::exec::{self, ChildOutput, MirrorFile};
use quality_exec_schema::schema::{Run, Step};
use quality_exec_schema::scratch::Scratch;
use quality_exec_schema::{launcher, wrapper};

use crate::RunnerError;

pub(crate) use quality_real_tools::REAL_TOOLS;

pub(crate) use explicit_steps::{
    Surroundings, checks_staged_names, reads_staged_names, reads_tool_files,
};
pub(crate) use pipeline::{ParsedRuns, run_real_pipeline_with_resolve, run_replayed_pipeline};
pub(crate) use read_sources::{plans_search_paths, reads_resolves, reads_sources};
pub(crate) use split::{is_delegated, split_stage};

const BICEP_CONFIG_REL: &str = "bicepconfig.json";
const BICEP_HOME_REL: &str = "dx-bicep/home";
const PKL_LSP_HOME_REL: &str = ".dx-pkl-lsp/home";
const TERRAFORM_PLUGIN_DIRS_ENV: &str = "DX_TERRAFORM_PLUGIN_DIRS";
const TERRAFORM_EMPTY_MIRROR_REL: &str = "dx-terraform/empty-mirror";
const DEADNIX_SHIPPED: &str = include_str!("../../configs/deadnix/config.txt");
const ZANUDA_SHIPPED: &str = include_str!("../../configs/zanuda/config.txt");
const JULIALINT_SHIPPED: &str = include_str!("../../configs/julialint/config.toml");

#[derive(Clone)]
pub(crate) struct RealTool {
    pub args: Vec<String>,
    pub binary: PathBuf,
    pub config_rel: Option<String>,
    pub dialect: Option<String>,
    pub dll_dirs: Vec<PathBuf>,
    pub edition: Option<String>,
    pub extra_env: Vec<(String, String)>,
    pub path_tools: Vec<PathTool>,
    pub search_paths: Vec<PathBuf>,
    pub tool_files: Vec<(String, Vec<u8>)>,
    pub upstream_diagnostics: Vec<PathBuf>,
}

impl RealTool {
    fn bound_config(&self) -> Option<&[u8]> {
        let rel = self.config_rel.as_deref()?;
        self.tool_files
            .iter()
            .find(|entry| entry.0 == rel)
            .map(|entry| entry.1.as_slice())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathTool {
    pub args: Vec<String>,
    pub binary: PathBuf,
    pub name: String,
}

pub(crate) type SpawnFn =
    fn(&[OsString], &Path, &[(OsString, OsString)]) -> io::Result<ChildOutput>;

type StagedPair = (String, PathBuf);

struct StagedScratch {
    pairs: Vec<StagedPair>,
    resolve_pairs: Vec<StagedPair>,
    scratch: Scratch,
    sibling_pairs: Vec<StagedPair>,
}

type AppliedClippy = (String, String, u64, u64);

pub(crate) struct RealBackend {
    argv_limit: fn(&OsStr) -> Option<usize>,
    clippy_fixes: RefCell<delegated::ClippyFixes>,
    last_stderr: RefCell<Vec<u8>>,
    replay: Option<RefCell<split::Replay>>,
    scratch_parent: PathBuf,
    scratch_roots: RefCell<Vec<PathBuf>>,
    shard: String,
    spawn: SpawnFn,
    tools: BTreeMap<String, RealTool>,
    unsafe_fixes: bool,
}

impl RealBackend {
    pub(crate) fn finish_replay(&self, producer: &str) -> Result<(), RunnerError> {
        self.replay
            .as_ref()
            .map_or(Ok(()), |replay| replay.borrow().finish(producer))
    }

    pub(crate) fn fresh_scratch(&self, tool_id: &str) -> Result<Scratch, RunnerError> {
        let scratch = Scratch::create(&self.scratch_parent)
            .map_err(|err| execution(tool_id, format!("scratch: {err}")))?;
        let mut roots = self.scratch_roots.borrow_mut();
        roots.push(scratch.root().to_path_buf());
        if let Some(name) = scratch.root().file_name() {
            roots.push(self.scratch_parent.join(name));
        }
        Ok(scratch)
    }

    pub(crate) fn located(&self, err: RunnerError) -> RunnerError {
        let (&RunnerError::ToolExecution {
            ref tool_id,
            ref detail,
        }
        | &RunnerError::ToolOutput {
            ref tool_id,
            ref detail,
        }) = &err
        else {
            return err;
        };
        let mut place = Vec::new();
        if !self.shard.is_empty() {
            place.push(format!("shard {}", self.shard));
        }
        if let Some(config) = self
            .tools
            .get(tool_id)
            .and_then(|tool| tool.config_rel.as_ref())
        {
            place.push(format!("config {config}"));
        }
        let mut text = detail.clone();
        if !place.is_empty() {
            text = format!("{text} ({})", place.join(", "));
        }
        let mapped = match err {
            RunnerError::ToolExecution {
                tool_id: failed_tool,
                ..
            } => RunnerError::ToolExecution {
                tool_id: failed_tool,
                detail: text,
            },
            RunnerError::ToolOutput {
                tool_id: failed_tool,
                ..
            } => RunnerError::ToolOutput {
                tool_id: failed_tool,
                detail: text,
            },
            other @ (RunnerError::EmptyProducer
            | RunnerError::UnknownCapability { .. }
            | RunnerError::EmptyStages
            | RunnerError::EmptyToolId { .. }
            | RunnerError::UnknownTool { .. }
            | RunnerError::EmptyClassIds { .. }
            | RunnerError::EmptyStageSources { .. }
            | RunnerError::DuplicateFile { .. }
            | RunnerError::InvalidUtf8 { .. }
            | RunnerError::MissingFile { .. }
            | RunnerError::UnplaceableFinding { .. }) => other,
        };
        with_stderr(mapped, &self.last_stderr.borrow())
    }

    #[must_use]
    pub(crate) fn new(tools: BTreeMap<String, RealTool>, scratch_parent: PathBuf) -> Self {
        Self {
            argv_limit: commands::native_argv_limit,
            clippy_fixes: RefCell::default(),
            last_stderr: RefCell::new(Vec::new()),
            replay: None,
            scratch_parent,
            scratch_roots: RefCell::new(Vec::new()),
            shard: String::new(),
            spawn: unset_spawn,
            tools,
            unsafe_fixes: false,
        }
    }

    #[must_use]
    pub(crate) const fn with_spawn(mut self, spawn: SpawnFn) -> Self {
        self.spawn = spawn;
        self
    }

    fn run(
        &self,
        tool_id: &str,
        tool: &RealTool,
        invocation: &Invocation,
        scratch: &Scratch,
    ) -> Result<ChildOutput, RunnerError> {
        self.last_stderr.borrow_mut().clear();
        if let Some(replay) = self.replay.as_ref() {
            let out = replay
                .borrow_mut()
                .next(tool_id, &invocation.argv, scratch.root())?;
            self.last_stderr.borrow_mut().clone_from(&out.stderr);
            return Ok(out);
        }
        let cwd = scratch.root().join(&invocation.cwd_rel);
        let mut env = base_env(tool_id, tool, scratch)?;
        let socket_dir = if uses_short_socket_dir(Os::host(), tool_env::short_tmp(tool_id)) {
            let short = quality_exec_schema::scratch::ShortTmp::create()
                .map_err(|err| execution(tool_id, format!("socket dir: {err}")))?;
            for &mut (ref key, ref mut value) in &mut env {
                if key == "TMPDIR" || key == "TEMP" || key == "TMP" {
                    short.path().as_os_str().clone_into(value);
                }
            }
            Some(short)
        } else {
            None
        };
        tool_env::apply(
            tool_id,
            tool,
            invocation.argv.first().map(Path::new),
            scratch,
            &mut env,
            Os::host(),
        )?;
        if !tool.dll_dirs.is_empty() {
            quality_exec_schema::env_key::prepend_paths(&mut env, "PATH", tool.dll_dirs.clone())
                .map_err(|err| execution(tool_id, format!("dll search path: {err}")))?;
        }
        let argv = spawn_argv(tool_id, invocation);
        if let Some(max) = argv.first().and_then(|program| (self.argv_limit)(program)) {
            let units = commands::argv_cost(&argv).1 + 2 * argv.len();
            if units > max {
                return Err(execution(
                    tool_id,
                    format!(
                        "selection too large for one {tool_id} spawn: {units} of {max} command-line characters"
                    ),
                ));
            }
        }
        let spawned = (self.spawn)(&argv, &cwd, &env)
            .map_err(|err| execution(tool_id, format!("spawn: {err}")));
        drop(socket_dir);
        let out = spawned?;
        self.last_stderr.borrow_mut().clone_from(&out.stderr);
        Ok(out)
    }

    pub(crate) fn scratch_roots(&self) -> Vec<PathBuf> {
        self.scratch_roots.borrow().clone()
    }

    pub(crate) fn supports(&self, tool_id: &str) -> bool {
        self.tools.contains_key(tool_id)
    }

    pub(crate) fn tool(&self, tool_id: &str) -> Result<&RealTool, RunnerError> {
        self.tools
            .get(tool_id)
            .ok_or_else(|| RunnerError::UnknownTool {
                tool_id: tool_id.to_owned(),
            })
    }

    #[must_use]
    pub(crate) fn with_replay(mut self, runs: Vec<Run>) -> Self {
        self.replay = Some(RefCell::new(split::Replay::new(runs)));
        self
    }

    #[must_use]
    pub(crate) fn with_shard(mut self, shard: &str) -> Self {
        shard.clone_into(&mut self.shard);
        self
    }

    #[must_use]
    pub(crate) const fn with_unsafe_fixes(mut self, unsafe_fixes: bool) -> Self {
        self.unsafe_fixes = unsafe_fixes;
        self
    }
}

fn config_lines(
    tool_id: &str,
    config: Option<&Path>,
    shipped: &str,
) -> Result<Vec<String>, RunnerError> {
    let text = match config {
        Some(path) => std::fs::read_to_string(path)
            .map_err(|err| execution(tool_id, format!("read {}: {err}", path.display())))?,
        None => shipped.to_owned(),
    };
    Ok(lines_of(&text))
}

fn lines_of(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn deadnix_reports(tool: &RealTool) -> Result<(bool, bool), RunnerError> {
    let text = match (tool.config_rel.as_deref(), tool.bound_config()) {
        (None, _) => DEADNIX_SHIPPED,
        (Some(_), Some(bytes)) => std::str::from_utf8(bytes)
            .map_err(|err| execution("deadnix", format!("config is not UTF-8: {err}")))?,
        (Some(rel), None) => {
            return Err(execution("deadnix", format!("config {rel} is not staged")));
        }
    };
    let reports = |name: &str| text.lines().map(str::trim).any(|line| line == name);
    Ok((reports("lambda-arg"), reports("lambda-pattern-names")))
}

fn lychee_online(tool: &RealTool) -> bool {
    tool.extra_env
        .iter()
        .any(|entry| entry.0 == "DX_LINT_ONLINE" && entry.1 == "1")
}

fn yamlfmt_document_start(tool: &RealTool) -> bool {
    tool.args.iter().any(|arg| arg == "document_start")
}

fn unset_spawn(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::other(format!(
        "no spawner is set for {}",
        argv.first()
            .map_or_else(String::new, |arg| arg.to_string_lossy().into_owned())
    )))
}

fn absolute_argv(argv: &[OsString]) -> Vec<OsString> {
    let mut out = argv.to_vec();
    if let Some(first) = out.first_mut() {
        let path = PathBuf::from(&*first);
        if !path.is_absolute()
            && let Ok(cwd) = std::env::current_dir()
        {
            *first = cwd.join(path).into_os_string();
        }
    }
    out
}

fn resolves_launcher(tool_id: &str) -> bool {
    tool_id == "psscriptanalyzer"
}

fn launcher_env(tool_id: &str, binary: &Path) -> Vec<(OsString, OsString)> {
    let path = if binary.is_absolute() {
        binary.to_owned()
    } else {
        std::env::current_dir().unwrap_or_default().join(binary)
    };
    launcher::runfiles_env(tool_env::runfiles(tool_id), &path)
}

fn execution(tool_id: &str, detail: String) -> RunnerError {
    RunnerError::ToolExecution {
        tool_id: tool_id.to_owned(),
        detail,
    }
}

fn missing_base(tool_id: &str) -> RunnerError {
    execution(
        tool_id,
        format!(
            "invariant: {tool_id} reached the runner with no bound config; the shipped config should be bound (dx bug)"
        ),
    )
}

fn parsed<T>(tool_id: &str, result: Result<T, ParseError>) -> Result<T, RunnerError> {
    result.map_err(|err| failed(quality_parse::failure(tool_id, err)))
}

fn parse_child(
    tool_id: &str,
    parser: &str,
    out: ChildOutput,
    names: &[&str],
    cwd: &Path,
) -> Result<Vec<FileFinding>, RunnerError> {
    parse_child_in(
        tool_id,
        parser,
        out,
        &quality_parse::Batch {
            around: &[],
            config: None,
            cwd,
            docs: &[],
            names,
            rels: &[],
            staged: names,
            subject: None,
            texts: &[],
        },
    )
}

fn parse_child_in(
    tool_id: &str,
    parser: &str,
    out: ChildOutput,
    batch: &quality_parse::Batch<'_>,
) -> Result<Vec<FileFinding>, RunnerError> {
    let output = quality_parse::Output {
        code: out.code,
        stderr: out.stderr,
        stdout: out.stdout,
    };
    quality_parse::parse_output(tool_id, parser, &output, batch).map_err(failed)
}

fn parse_read(
    call: &check::CheckCall<'_>,
    parser: &str,
    out: &ChildOutput,
    names: &[&str],
) -> Result<Vec<FileFinding>, RunnerError> {
    let inputs = names
        .iter()
        .map(|name| {
            std::fs::read(name)
                .map_err(|err| execution(call.tool_id, format!("read {name}: {err}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let texts: Vec<&[u8]> = inputs.iter().map(Vec::as_slice).collect();
    parse_child_in(
        call.tool_id,
        parser,
        out.clone(),
        &quality_parse::Batch {
            around: &[],
            config: None,
            cwd: call.staged.scratch.root(),
            docs: &[],
            names,
            rels: &[],
            staged: names,
            subject: None,
            texts: &texts,
        },
    )
}

fn staged_texts(call: &check::CheckCall<'_>) -> Result<Vec<Vec<u8>>, RunnerError> {
    call.staged
        .pairs
        .iter()
        .map(|pair| {
            std::fs::read(&pair.1)
                .map_err(|err| execution(call.tool_id, format!("read {}: {err}", pair.0)))
        })
        .collect()
}

fn parse_staged(
    call: &check::CheckCall<'_>,
    parser: &str,
    out: ChildOutput,
    with_texts: bool,
) -> Result<Vec<FileFinding>, RunnerError> {
    with_staged(call, with_texts, |batch| {
        parse_child_in(call.tool_id, parser, out, batch)
    })
}

fn with_staged<T>(
    call: &check::CheckCall<'_>,
    with_texts: bool,
    parse: impl FnOnce(&quality_parse::Batch<'_>) -> Result<T, RunnerError>,
) -> Result<T, RunnerError> {
    let subject = parse_subject(call.tool_id, call.tool);
    let pairs = &call.staged.pairs;
    let owned: Vec<String> = pairs
        .iter()
        .map(|pair| pair.1.to_string_lossy().into_owned())
        .collect();
    let names: Vec<&str> = owned.iter().map(String::as_str).collect();
    let rels: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
    let inputs = if with_texts {
        staged_texts(call)?
    } else {
        Vec::new()
    };
    let texts: Vec<&[u8]> = inputs.iter().map(Vec::as_slice).collect();
    parse(&quality_parse::Batch {
        around: &[],
        config: call.config.and_then(Path::to_str),
        cwd: call.staged.scratch.root(),
        docs: &[],
        names: &names,
        rels: &rels,
        staged: &names,
        subject: subject.as_deref(),
        texts: &texts,
    })
}

fn parse_known(
    call: &check::CheckCall<'_>,
    parser: &str,
    out: ChildOutput,
    checked: &[&StagedPair],
) -> Result<Vec<FileFinding>, RunnerError> {
    with_batch(call, checked, |batch| {
        parse_child_in(call.tool_id, parser, out, batch)
    })
}

fn with_batch<T>(
    call: &check::CheckCall<'_>,
    checked: &[&StagedPair],
    parse: impl FnOnce(&quality_parse::Batch<'_>) -> Result<T, RunnerError>,
) -> Result<T, RunnerError> {
    let subject = parse_subject(call.tool_id, call.tool);
    let read = |pair: &StagedPair| -> Result<(String, String, String), RunnerError> {
        let bytes = std::fs::read(&pair.1)
            .map_err(|err| execution(call.tool_id, format!("read {}: {err}", pair.0)))?;
        Ok((
            pair.1.to_string_lossy().into_owned(),
            pair.0.clone(),
            String::from_utf8_lossy(&bytes).into_owned(),
        ))
    };
    let owned = call
        .staged
        .pairs
        .iter()
        .map(read)
        .collect::<Result<Vec<_>, _>>()?;
    let context = call
        .staged
        .sibling_pairs
        .iter()
        .chain(&call.staged.resolve_pairs)
        .map(read)
        .collect::<Result<Vec<_>, _>>()?;
    let staged: Vec<&str> = owned.iter().map(|entry| entry.0.as_str()).collect();
    let around: Vec<(&str, &str)> = context
        .iter()
        .map(|entry| (entry.0.as_str(), entry.1.as_str()))
        .collect();
    let docs: Vec<(&str, &str)> = owned
        .iter()
        .chain(&context)
        .map(|entry| (entry.1.as_str(), entry.2.as_str()))
        .collect();
    let picked: Vec<&(String, String, String)> = owned
        .iter()
        .filter(|entry| checked.iter().any(|pair| pair.0 == entry.1))
        .collect();
    let names: Vec<&str> = picked.iter().map(|entry| entry.0.as_str()).collect();
    let rels: Vec<&str> = picked.iter().map(|entry| entry.1.as_str()).collect();
    let texts: Vec<&[u8]> = picked.iter().map(|entry| entry.2.as_bytes()).collect();
    parse(&quality_parse::Batch {
        around: &around,
        config: call.config.and_then(Path::to_str),
        cwd: call.staged.scratch.root(),
        docs: &docs,
        names: &names,
        rels: &rels,
        staged: &staged,
        subject: subject.as_deref(),
        texts: &texts,
    })
}

fn owned_findings(
    call: &check::CheckCall<'_>,
    found: Vec<FileFinding>,
) -> Result<Vec<FileFinding>, RunnerError> {
    let shown = |path: &PathBuf| path.to_string_lossy().into_owned();
    let staged: Vec<String> = call
        .staged
        .pairs
        .iter()
        .map(|pair| shown(&pair.1))
        .collect();
    let resolves: Vec<String> = call
        .staged
        .resolve_pairs
        .iter()
        .map(|pair| shown(&pair.1))
        .collect();
    let staged: Vec<&str> = staged.iter().map(String::as_str).collect();
    let around: Vec<(&str, &str)> = resolves
        .iter()
        .map(String::as_str)
        .zip(call.staged.resolve_pairs.iter().map(|pair| pair.0.as_str()))
        .collect();
    quality_parse::owned_findings(call.tool_id, found, &staged, &around).map_err(failed)
}

fn parse_resolved(
    call: &check::CheckCall<'_>,
    parser: &str,
    out: ChildOutput,
    root: &Path,
    resolved: &[PathBuf],
) -> Result<Vec<FileFinding>, RunnerError> {
    let subject = parse_subject(call.tool_id, call.tool);
    let pairs = &call.staged.pairs;
    let owned: Vec<String> = resolved
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let names: Vec<&str> = owned.iter().map(String::as_str).collect();
    let rels: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
    let inputs = staged_texts(call)?;
    let texts: Vec<&[u8]> = inputs.iter().map(Vec::as_slice).collect();
    let mut found = parse_child_in(
        call.tool_id,
        parser,
        out,
        &quality_parse::Batch {
            around: &[],
            config: call.config.and_then(Path::to_str),
            cwd: root,
            docs: &[],
            names: &names,
            rels: &rels,
            staged: &names,
            subject: subject.as_deref(),
            texts: &texts,
        },
    )?;
    for each in &mut found {
        if let Some(pair) = names
            .iter()
            .position(|name| *name == each.file)
            .and_then(|at| pairs.get(at))
        {
            each.file = pair.1.to_string_lossy().into_owned();
        }
    }
    Ok(found)
}

fn each_file(
    backend: &RealBackend,
    call: &check::CheckCall<'_>,
    build: impl Fn(&Path) -> Invocation,
) -> Result<Vec<FileFinding>, RunnerError> {
    each_file_as(backend, call, call.tool_id, build)
}

fn each_file_as(
    backend: &RealBackend,
    call: &check::CheckCall<'_>,
    parser: &str,
    build: impl Fn(&Path) -> Invocation,
) -> Result<Vec<FileFinding>, RunnerError> {
    let scratch = &call.staged.scratch;
    let owned: Vec<String> = call
        .staged
        .pairs
        .iter()
        .map(|pair| pair.1.to_string_lossy().into_owned())
        .collect();
    let staged: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut found = Vec::new();
    for pair in &call.staged.pairs {
        let workspace = &pair.0;
        let absolute = &pair.1;
        let out = backend.run(call.tool_id, call.tool, &build(absolute), scratch)?;
        let input = std::fs::read(absolute)
            .map_err(|err| execution(call.tool_id, format!("read {workspace}: {err}")))?;
        let name = absolute.to_string_lossy();
        found.extend(parse_child_in(
            call.tool_id,
            parser,
            out,
            &quality_parse::Batch {
                around: &[],
                config: call.config.and_then(Path::to_str),
                cwd: scratch.root(),
                docs: &[],
                names: &[name.as_ref()],
                rels: &[workspace.as_str()],
                staged: &staged,
                subject: None,
                texts: &[&input],
            },
        )?);
    }
    Ok(found)
}

pub(crate) fn parse_subject(tool_id: &str, tool: &RealTool) -> Option<String> {
    match tool_id {
        "container_structure_test" | "trivy_image_config" => Some(
            Path::new(tool.args.first()?)
                .file_name()?
                .to_str()?
                .to_owned(),
        ),
        "helm" | "trivy_config" => config_tools::helm_chart_root(tool),
        _ => None,
    }
}

pub(crate) fn step_parsers(
    backend: &RealBackend,
    tool_id: &str,
    capability: &str,
    steps: &[Step],
) -> Result<Vec<String>, RunnerError> {
    let tool = backend.tool(tool_id)?;
    if tool_id == bicep::TOOL.id {
        return Ok(bicep::parsers(capability)
            .iter()
            .zip(steps)
            .map(|(parser, _)| (*parser).to_owned())
            .collect());
    }
    if explicit_steps::is_explicit(tool_id, capability) {
        return Ok(match tool_id {
            "capnp" | "flatc" | "thrift" => steps
                .iter()
                .map(|_| schema::schema_parser(tool_id, capability))
                .collect(),
            "buf" => {
                let (first, rest) = match capability {
                    "format" => ("buf_format", "buf_format"),
                    "typecheck" => ("buf_build", "buf_build"),
                    _ => ("buf_lint", "buf_breaking"),
                };
                iter::once(first)
                    .chain(iter::repeat(rest))
                    .zip(steps)
                    .map(|(parser, _)| parser.to_owned())
                    .collect()
            }
            "cue" => steps.iter().map(|_| "cue_vet".to_owned()).collect(),
            "opa" => steps.iter().map(|_| "opa_check".to_owned()).collect(),
            "pkl" => steps.iter().map(|_| "pkl_eval".to_owned()).collect(),
            "qmllint" => steps
                .iter()
                .map(|_| native::qmllint_parser(capability).to_owned())
                .collect(),
            "terraform" => steps
                .iter()
                .zip(
                    [
                        "terraform_preflight",
                        "terraform_init",
                        "terraform_validate",
                    ]
                    .iter()
                    .cycle(),
                )
                .map(|(_, parser)| (*parser).to_owned())
                .collect(),
            "trivy_config" => config_tools::trivy_config_parsers(tool, steps),
            "avro_tools"
            | "helm"
            | "redocly"
            | "taplo"
            | "ty"
            | "container_structure_test"
            | "credo"
            | "dialyzer"
            | "elvis"
            | "fortitude"
            | "fsharplint"
            | "jet"
            | "julialint"
            | "luals"
            | "markdown_check"
            | "pkl_lsp"
            | "pmd"
            | "regal"
            | "scalafix"
            | "spotbugs"
            | "sqlfluff"
            | "tflint"
            | "trivy_image_config"
            | "weeder"
            | "zanuda" => steps.iter().map(|_| tool_id.to_owned()).collect(),
            _ => Vec::new(),
        });
    }
    let parser = single_run::parser(tool_id)
        .or_else(|| config_tools::parser(tool_id, capability))
        .or_else(|| jvm::parser(tool_id))
        .or_else(|| native::parser(tool_id, tool, capability))
        .or_else(|| python::parser(tool_id, capability))
        .or_else(|| scripting::parser(tool_id))
        .or_else(|| web::parser(tool_id, capability))
        .or_else(|| {
            [
                cfn_lint::TOOL.id,
                cmakelint::TOOL.id,
                kubeconform::TOOL.id,
                rustfmt::TOOL.id,
            ]
            .into_iter()
            .find(|id| *id == tool_id)
        });
    Ok(parser.map_or_else(Vec::new, |parser| {
        steps.iter().map(|_| parser.to_owned()).collect()
    }))
}

fn failed(failure: quality_parse::Failure) -> RunnerError {
    match failure {
        quality_parse::Failure::Execution { detail, tool_id } => {
            RunnerError::ToolExecution { detail, tool_id }
        }
        quality_parse::Failure::MissingFile { path } => RunnerError::MissingFile { path },
        quality_parse::Failure::Output { detail, tool_id } => {
            RunnerError::ToolOutput { detail, tool_id }
        }
        quality_parse::Failure::Unplaceable { detail, tool_id } => {
            RunnerError::UnplaceableFinding { detail, tool_id }
        }
    }
}

fn with_stderr(err: RunnerError, stderr: &[u8]) -> RunnerError {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text.trim().lines().collect();
    let tail = lines
        .get(lines.len().saturating_sub(20)..)
        .unwrap_or_default()
        .join("\n");
    let already = matches!(&err,
        &RunnerError::ToolOutput { ref detail, .. } | &RunnerError::ToolExecution { ref detail, .. }
        if detail.contains(&tail));
    if tail.is_empty() || already {
        return err;
    }
    match err {
        RunnerError::ToolOutput { tool_id, detail } => RunnerError::ToolOutput {
            tool_id,
            detail: format!("{detail}: {tail}"),
        },
        RunnerError::ToolExecution { tool_id, detail } => RunnerError::ToolExecution {
            tool_id,
            detail: format!("{detail}: {tail}"),
        },
        other @ (RunnerError::EmptyProducer
        | RunnerError::UnknownCapability { .. }
        | RunnerError::EmptyStages
        | RunnerError::EmptyToolId { .. }
        | RunnerError::UnknownTool { .. }
        | RunnerError::EmptyClassIds { .. }
        | RunnerError::EmptyStageSources { .. }
        | RunnerError::DuplicateFile { .. }
        | RunnerError::InvalidUtf8 { .. }
        | RunnerError::MissingFile { .. }
        | RunnerError::UnplaceableFinding { .. }) => other,
    }
}

fn reanchor(
    tool_id: &str,
    pairs: &[(String, PathBuf)],
    workspace: &str,
) -> Result<PathBuf, RunnerError> {
    pairs
        .iter()
        .find(|(known, _)| known == workspace)
        .map(|(_, absolute)| absolute.clone())
        .ok_or_else(|| RunnerError::UnplaceableFinding {
            tool_id: tool_id.to_owned(),
            detail: format!("finding names unstaged file: {workspace}"),
        })
}

fn write_all(scratch: &Scratch, tool_id: &str, mirrors: &[MirrorFile]) -> Result<(), RunnerError> {
    exec::materialize(scratch, mirrors)
        .map(|_| ())
        .map_err(|err| execution(tool_id, format!("materialize: {err}")))
}

fn cleaned<T>(tool_id: &str, scratch: Scratch, value: T) -> Result<T, RunnerError> {
    scratch
        .close()
        .map_err(|err| execution(tool_id, format!("scratch cleanup: {err}")))?;
    Ok(value)
}

fn fortran_free_form(path: &Path) -> bool {
    !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("f"))
}

fn parent_rel(rel: &str) -> String {
    Path::new(rel)
        .parent()
        .and_then(|parent| parent.to_str())
        .unwrap_or_default()
        .to_owned()
}

fn base_env(
    tool_id: &str,
    tool: &RealTool,
    scratch: &Scratch,
) -> Result<Vec<(OsString, OsString)>, RunnerError> {
    let extra: Vec<(OsString, OsString)> = tool
        .extra_env
        .iter()
        .map(|(key, value)| (OsString::from(key), OsString::from(value)))
        .collect();
    let ambient: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let mut env = exec::hermetic_env(scratch.root(), &extra, &ambient);
    env.extend(launcher_env(tool_id, &tool.binary));
    if !tool.path_tools.is_empty() {
        let dir = scratch.root().join(wrapper::PATH_TOOLS_DIR);
        std::fs::create_dir_all(&dir)
            .map_err(|err| execution(tool_id, format!("path tools dir: {err}")))?;
        for helper in &tool.path_tools {
            let wrapper_env = launcher_env(&helper.name, &helper.binary);
            let vars: Vec<(String, String)> = wrapper_env
                .iter()
                .map(|(key, value)| {
                    (
                        key.to_string_lossy().into_owned(),
                        value.to_string_lossy().into_owned(),
                    )
                })
                .collect();
            wrapper::write_path_wrapper(
                &dir,
                &helper.name,
                &helper.binary.to_string_lossy(),
                &helper.args,
                &vars,
            )
            .map_err(|err| execution(tool_id, format!("path tool {}: {err}", helper.name)))?;
        }
        quality_exec_schema::env_key::set(&mut env, "PATH", dir.into_os_string());
    }
    Ok(env)
}

fn spawn_argv(tool_id: &str, invocation: &Invocation) -> Vec<OsString> {
    let mut argv = absolute_argv(&invocation.argv);
    if resolves_launcher(tool_id)
        && let Some(first) = argv.first_mut()
        && let Ok(real) = std::fs::canonicalize(&*first)
    {
        *first = real.into_os_string();
    }
    argv
}

fn sole<T>(items: &[T]) -> Option<&T> {
    items.first().filter(|_| items.len() == 1)
}

fn has_extension<P: AsRef<Path>>(path: P, extension: &str) -> bool {
    path.as_ref()
        .extension()
        .is_some_and(|found| found == extension)
}

#[cfg(test)]
pub(crate) use pipeline::{run_real_pipeline, run_real_pipeline_with_siblings};

#[cfg(test)]
pub(crate) use split::split_tool_ids;

#[cfg(test)]
#[path = "real_core.rs"]
mod real_core;

#[cfg(test)]
#[path = "real_delegated/mod.rs"]
mod real_delegated;

#[cfg(test)]
#[path = "real_fixtures.rs"]
mod real_fixtures;

#[cfg(test)]
#[path = "real_helm.rs"]
mod real_helm;

#[cfg(test)]
#[path = "real_tools/mod.rs"]
mod real_tools;

#[cfg(test)]
#[path = "real_weeder.rs"]
mod real_weeder;

fn uses_short_socket_dir(os: Os, tool_wants_short: bool) -> bool {
    os != Os::Windows && tool_wants_short
}

#[cfg(test)]
mod tests {
    use super::{
        REAL_TOOLS, absolute_argv, launcher_env, parsed, resolves_launcher, spawn_argv, tool_env,
        uses_short_socket_dir,
    };
    use crate::RunnerError;
    use alloc::collections::{BTreeMap, BTreeSet};
    use dx_path_core::host::Os;
    use quality_exec_schema::schema::Runfiles;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use quality_finding::common::ParseError;

    #[test]
    fn short_socket_dirs_are_for_unix_hosts_whose_tool_asks() {
        for (os, wants, expected) in [
            (Os::Linux, true, true),
            (Os::Linux, false, false),
            (Os::Macos, true, true),
            (Os::Macos, false, false),
            (Os::Windows, true, false),
            (Os::Windows, false, false),
        ] {
            assert_eq!(uses_short_socket_dir(os, wants), expected, "{os:?} {wants}");
        }
    }

    fn out(scratch: &dx_test_scratch::TempDir) -> PathBuf {
        scratch.path().join("out")
    }

    #[test]
    fn sole_yields_only_a_single_item() {
        assert_eq!(super::sole::<u8>(&[]), None);
        assert_eq!(super::sole(&[7u8]), Some(&7u8));
        assert_eq!(super::sole(&[7u8, 8u8]), None);
    }

    #[test]
    fn incomplete_analysis_is_a_tool_execution_failure() {
        for tool in ["buf", "fantomas", "roslyn", "sarif"] {
            let err = parsed::<()>(
                tool,
                Err(ParseError::Incomplete {
                    detail: "import failed".to_owned(),
                    tool: "tool",
                }),
            )
            .expect_err("incomplete fails");
            assert!(matches!(err, RunnerError::ToolExecution { .. }), "{err}");
            let text = err.to_string();
            assert!(!text.contains("invalid tool output"), "{text}");
            assert!(
                text.contains("analysis was incomplete: import failed"),
                "{text}"
            );
        }
    }

    #[test]
    fn other_parse_errors_stay_tool_output_failures() {
        let err = parsed::<()>(
            "taplo",
            Err(ParseError::Json {
                detail: "bad".to_owned(),
                tool: "taplo",
            }),
        )
        .expect_err("json fails");
        assert!(matches!(err, RunnerError::ToolOutput { .. }), "{err}");
    }

    #[test]
    fn a_tool_failure_names_the_shard_the_config_and_the_stderr_tail() {
        let tool = super::RealTool {
            config_rel: Some("conf/ruff.toml".to_owned()),
            ..super::real_fixtures::plain_tool()
        };
        let backend = super::RealBackend::new(
            BTreeMap::from([("ruff".to_owned(), tool)]),
            PathBuf::from("/scratch"),
        )
        .with_shard("py");
        *backend.last_stderr.borrow_mut() = b"first\nboom\n".to_vec();
        let execution = backend.located(super::execution("ruff", "spawn: gone".to_owned()));
        assert_eq!(
            execution.to_string(),
            "tool execution failed for ruff: spawn: gone (shard py, config conf/ruff.toml): first\nboom"
        );
        let output = backend.located(RunnerError::ToolOutput {
            tool_id: "ruff".to_owned(),
            detail: "exit 2".to_owned(),
        });
        assert_eq!(
            output.to_string(),
            "invalid tool output for ruff: exit 2 (shard py, config conf/ruff.toml): first\nboom"
        );
    }

    #[test]
    fn an_output_error_carries_the_tool_stderr_tail() {
        use core::fmt::Write as _;
        let error = || RunnerError::ToolOutput {
            tool_id: "fsharplint".to_owned(),
            detail: "exit 1 (want 0)".to_owned(),
        };
        let stderr = (1i32..=25i32).fold(String::new(), |mut text, n| {
            writeln!(text, "line {n}").unwrap();
            text
        });
        let RunnerError::ToolOutput { detail, .. } = super::with_stderr(error(), stderr.as_bytes())
        else {
            panic!("kind changed");
        };
        assert!(detail.starts_with("exit 1 (want 0): line 6\n"), "{detail}");
        assert!(detail.ends_with("line 25"), "{detail}");
        assert_eq!(
            super::with_stderr(error(), b" \n").to_string(),
            error().to_string()
        );
    }

    #[test]
    fn a_tool_is_always_given_its_binary_as_an_absolute_path() {
        let relative = [
            OsString::from("bazel-out/bin/tool"),
            OsString::from("--check"),
        ];
        let absolute = absolute_argv(&relative);
        assert!(Path::new(&absolute[0]).is_absolute());
        assert_eq!(absolute[1], relative[1]);
        let scratch = dx_test_scratch::tempdir("real-out");
        let already = [out(&scratch).join("bin").join("tool").into_os_string()];
        assert_eq!(absolute_argv(&already)[0], already[0]);
        assert_eq!(absolute_argv(&[]), Vec::<OsString>::new());
    }

    #[test]
    fn spawn_argv_makes_the_binary_absolute() {
        let invocation = quality_commands::commands::Invocation {
            argv: vec![
                OsString::from("bazel-out/bin/ruff"),
                OsString::from("check"),
            ],
            cwd_rel: String::new(),
        };
        let argv = spawn_argv("ruff", &invocation);
        assert!(Path::new(&argv[0]).is_absolute());
        assert!(argv[0].len() > invocation.argv[0].len());
        assert_eq!(argv[1], invocation.argv[1]);
    }

    #[test]
    fn the_manifest_sits_beside_the_binary() {
        let scratch = dx_test_scratch::tempdir("real-out");
        let binary = out(&scratch).join("bin").join("pydoclint");
        let env = launcher_env("pydoclint", &binary);
        assert_eq!(
            env,
            vec![(
                OsString::from("RUNFILES_MANIFEST_FILE"),
                OsString::from(format!(
                    "{}.runfiles_manifest",
                    dx_path_core::native(&binary)
                ))
            )]
        );
    }

    #[test]
    fn a_windows_launcher_keeps_its_own_suffix() {
        let scratch = dx_test_scratch::tempdir("real-out");
        for name in ["prettier_/prettier.bat", "prettier.exe"] {
            let binary = out(&scratch).join("bin").join(name);
            let env = launcher_env("pydoclint", &binary);
            assert_eq!(
                env,
                vec![(
                    OsString::from("RUNFILES_MANIFEST_FILE"),
                    OsString::from(format!(
                        "{}.runfiles_manifest",
                        dx_path_core::native(&binary)
                    ))
                )]
            );
        }
    }

    #[test]
    fn a_launcher_without_a_manifest_gets_its_runfiles_tree() {
        let scratch = dx_test_scratch::tempdir("real-out");
        let binary = out(&scratch).join("bin").join("rst2html");
        let tree = out(&scratch).join("bin").join("rst2html.runfiles");
        std::fs::create_dir_all(tree.join("_main")).expect("runfiles tree");
        let env = launcher_env("rst2html", &binary);
        assert_eq!(
            env,
            vec![(OsString::from("RUNFILES_DIR"), tree.into_os_string())]
        );
    }

    #[test]
    fn a_manifest_wins_over_the_tree() {
        let scratch = dx_test_scratch::tempdir("real-out");
        let binary = out(&scratch).join("bin").join("rst2html");
        std::fs::create_dir_all(out(&scratch).join("bin").join("rst2html.runfiles"))
            .expect("runfiles tree");
        let manifest = format!("{}.runfiles_manifest", binary.display());
        std::fs::write(&manifest, "").expect("wrote manifest");
        assert_eq!(
            launcher_env("rst2html", &binary),
            vec![(
                OsString::from("RUNFILES_MANIFEST_FILE"),
                OsString::from(manifest)
            )]
        );
    }

    #[test]
    fn a_manifest_named_without_the_suffix_is_taken_when_it_exists() {
        let dir = dx_test_scratch::tempdir("dx-quality-");
        let bare = dir.path().join("prettier");
        let named = format!("{}.runfiles_manifest", bare.display());
        std::fs::write(&named, "").expect("wrote manifest");
        assert_eq!(
            launcher_env("prettier", &dir.path().join("prettier.bat")),
            vec![(
                OsString::from("RUNFILES_MANIFEST_FILE"),
                OsString::from(named)
            )]
        );
    }

    #[test]
    fn python_tools_read_their_own_runfiles_everywhere() {
        for tool_id in [
            "ansible_lint",
            "cfn_lint",
            "cmakelint",
            "djlint",
            "docstrfmt",
            "mbake",
            "pydoclint",
            "rst2html",
            "sqlfluff",
            "yamllint",
        ] {
            assert_eq!(tool_env::runfiles(tool_id), Runfiles::Own, "{tool_id}");
        }
    }

    #[test]
    fn the_powershell_launcher_is_resolved_through_symlinks() {
        assert!(resolves_launcher("psscriptanalyzer"));
        assert!(!resolves_launcher("buildifier"));
    }

    #[test]
    fn julia_launchers_keep_their_symlink_path() {
        assert!(!resolves_launcher("julia_format"));
        assert!(!resolves_launcher("julialint"));
    }

    #[test]
    fn javascript_tools_take_a_manifest_only_when_present() {
        for tool_id in [
            "asciidoctor",
            "eslint",
            "gplint",
            "graphql_eslint",
            "prettier",
            "redocly",
            "remark",
            "stylelint",
        ] {
            assert_eq!(
                tool_env::runfiles(tool_id),
                Runfiles::OwnIfPresent,
                "{tool_id}"
            );
        }
    }

    #[test]
    fn a_javascript_manifest_is_taken_only_when_it_exists() {
        let dir = dx_test_scratch::tempdir("dx-quality-");
        let binary = dir.path().join("prettier");
        std::fs::create_dir_all(dir.path().join("prettier.runfiles")).expect("runfiles tree");
        assert_eq!(launcher_env("prettier", &binary), Vec::new());
        let named = dir.path().join("prettier.runfiles_manifest");
        std::fs::write(&named, "").expect("wrote manifest");
        assert_eq!(
            launcher_env("prettier", &binary),
            vec![(
                OsString::from("RUNFILES_MANIFEST_FILE"),
                named.into_os_string()
            )]
        );
    }

    #[test]
    fn a_tool_that_finds_its_own_tree_is_left_alone() {
        let dir = dx_test_scratch::tempdir("dx-quality-");
        let binary = dir.path().join("biome");
        std::fs::write(dir.path().join("biome.runfiles_manifest"), "").expect("wrote manifest");
        for tool_id in ["buildifier", "biome"] {
            assert_eq!(tool_env::runfiles(tool_id), Runfiles::None, "{tool_id}");
            assert_eq!(launcher_env(tool_id, &binary), Vec::new(), "{tool_id}");
        }
    }

    #[test]
    fn every_real_tool_has_exactly_one_tool_def() {
        for &tool_id in REAL_TOOLS {
            let count = super::check::all_tool_defs()
                .filter(|def| def.id == tool_id)
                .count();
            assert_eq!(count, 1, "{tool_id} has {count} ToolDefs");
        }
    }

    #[test]
    fn keep_sorted_runner_edge_is_present() {
        assert!(REAL_TOOLS.contains(&"keep_sorted"));
    }

    #[test]
    fn quality_page_lists_every_real_tool() {
        const QUALITY_DOC: &str = include_str!("../../../../docs/cli/commands/quality.md");
        let listed: Vec<&str> = QUALITY_DOC
            .lines()
            .filter_map(|line| line.strip_prefix("| `"))
            .filter_map(|row| row.split_once(" |").map(|(names, _)| names))
            .flat_map(|names| names.split(", "))
            .map(|name| name.trim_matches('`'))
            .collect();
        for &tool_id in REAL_TOOLS {
            assert!(
                listed.contains(&tool_id),
                "{tool_id} has no row in docs/cli/commands/quality.md"
            );
        }
    }

    #[test]
    fn quality_page_not_on_cells_match_the_tool_registry() {
        const QUALITY_DOC: &str = include_str!("../../../../docs/cli/commands/quality.md");
        let text = std::fs::read_to_string(dx_testing::env_file("DX_TOOLS_SUPPORT_JSON"))
            .expect("tool support json");
        let support: BTreeMap<String, Vec<serde_json::Value>> =
            serde_json::from_str(&text).expect("tool support parses");
        let not_on: BTreeMap<&str, BTreeSet<BTreeSet<&str>>> = support
            .iter()
            .map(|(id, entries)| {
                let sets = entries
                    .iter()
                    .map(|entry| {
                        let unsupported = entry.get("unsupported").and_then(|u| u.as_object());
                        dx_platforms::SUPPORTED_PLATFORMS
                            .iter()
                            .copied()
                            .filter(|p| unsupported.is_some_and(|u| u.contains_key(*p)))
                            .collect()
                    })
                    .collect();
                (id.as_str(), sets)
            })
            .collect();
        let mut in_table = false;
        let mut checked = 0;
        for line in QUALITY_DOC.lines() {
            if line == "| Tool | Checks | Not on |" {
                in_table = true;
                continue;
            }
            if !line.starts_with('|') {
                in_table = false;
            }
            let Some(tool_row) = line.strip_prefix("| `").filter(|_| in_table) else {
                continue;
            };
            let cells: Vec<&str> = tool_row.split(" |").map(str::trim).collect();
            let cell: BTreeSet<&str> = cells[2]
                .split(", ")
                .filter(|name| !name.is_empty())
                .map(|name| name.trim_matches('`'))
                .collect();
            for name in cells[0].split(", ").map(|name| name.trim_matches('`')) {
                let sets = not_on
                    .get(name)
                    .unwrap_or_else(|| panic!("{name} is not in the tool registry"));
                let Some(want) = sets.first().filter(|_| sets.len() == 1) else {
                    continue;
                };
                assert_eq!(&cell, want, "Not on cell of {name}");
                checked += 1;
            }
        }
        assert!(checked > 0, "no Not on cell was checked");
    }
}
