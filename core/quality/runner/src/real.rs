use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

use quality_adapter::commands::{self, Invocation};
use quality_adapter::exec::{self, ChildOutput, MirrorFile, Scratch};
use quality_adapter::launch;
use quality_adapter::parsers::ParseError;

use crate::RunnerError;

pub use quality_real_tools::REAL_TOOLS;

const BICEP_CONFIG_REL: &str = "bicepconfig.json";
const BICEP_HOME_REL: &str = "dx-bicep/home";
const PKL_LSP_HOME_REL: &str = ".dx-pkl-lsp/home";
const BUF_CACHE_REL: &str = "dx-buf/cache";
const TOMBI_CACHE_REL: &str = "dx-tombi/cache";
const TOMBI_REPORT_REL: &str = "dx-tombi/report.json";
const LATEXINDENT_HOME_REL: &str = "dx-latexindent/home";
const LATEXINDENT_PAR_DIR: &str = "dx-latexindent-par";
const TERRAFORM_PLUGIN_DIRS_ENV: &str = "DX_TERRAFORM_PLUGIN_DIRS";
const TERRAFORM_EMPTY_MIRROR_REL: &str = "dx-terraform/empty-mirror";
const TERRAFORM_CLI_CONFIG_REL: &str = "dx-terraform/cli.tfrc";
const TFLINT_PLUGIN_DIR_REL: &str = "dx-tflint-plugins";
const PATH_TOOLS_DIR_REL: &str = "dx-path-tools";
const DEADNIX_SHIPPED: &str = include_str!("../../configs/deadnix/config.txt");
const ZANUDA_SHIPPED: &str = include_str!("../../configs/zanuda/config.txt");
const JULIALINT_SHIPPED: &str = include_str!("../../configs/julialint/config.toml");

fn config_lines(
    tool_id: &str,
    config: Option<&Path>,
    shipped: &str,
) -> Result<Vec<String>, RunnerError> {
    let text = match config {
        Some(path) => fs::read_to_string(path)
            .map_err(|err| execution(tool_id, format!("read {}: {err}", path.display())))?,
        None => shipped.to_owned(),
    };
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

const CUE_STATE_REL: &str = ".dx-cue-state";
const SELENE_STD_FILE: &str = "lua54.yml";
const SELENE_STD_BYTES: &[u8] = include_bytes!("../../../../lua/private/quality/lua54.yml");

/// Real tool.
pub struct RealTool {
    /// Binary.
    pub binary: PathBuf,
    /// Extra env.
    pub extra_env: Vec<(String, String)>,
    /// Config rel.
    pub config_rel: Option<String>,
    /// Edition.
    pub edition: Option<String>,
    /// Dialect.
    pub dialect: Option<String>,
    /// Args.
    pub args: Vec<String>,
    /// Tool files.
    pub tool_files: Vec<(String, Vec<u8>)>,
    /// Upstream diagnostics.
    pub upstream_diagnostics: Vec<PathBuf>,
    /// Search paths.
    pub search_paths: Vec<PathBuf>,
    /// Path tools.
    pub path_tools: Vec<PathTool>,
}

fn yamlfmt_document_start(tool: &RealTool) -> bool {
    tool.args.iter().any(|arg| arg == "document_start")
}

/// Path tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathTool {
    /// Name.
    pub name: String,
    /// Binary.
    pub binary: PathBuf,
    /// Args.
    pub args: Vec<String>,
}

/// Spawn fn.
pub type SpawnFn = fn(&[OsString], &Path, &[(OsString, OsString)]) -> io::Result<ChildOutput>;

type StagedPair = (String, PathBuf);

struct StagedScratch {
    scratch: Scratch,
    pairs: Vec<StagedPair>,
    sibling_pairs: Vec<StagedPair>,
    resolve_pairs: Vec<StagedPair>,
}

/// Real backend.
pub struct RealBackend {
    tools: BTreeMap<String, RealTool>,
    scratch_parent: PathBuf,
    spawn: SpawnFn,
    argv_limit: fn(&OsStr) -> Option<usize>,
    shard: String,
    unsafe_fixes: bool,
    last_stderr: core::cell::RefCell<Vec<u8>>,
}

/// Real spawn.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn real_spawn(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    exec::spawn(argv, cwd, env)
}

fn absolute_argv(argv: &[OsString]) -> Vec<OsString> {
    let mut out = argv.to_vec();
    if let Some(first) = out.first_mut() {
        let path = PathBuf::from(&*first);
        if !path.is_absolute()
            && let Ok(cwd) = env::current_dir()
        {
            *first = cwd.join(path).into_os_string();
        }
    }
    out
}

fn own_runfiles_env(binary: &Path) -> Vec<(OsString, OsString)> {
    let path = if binary.is_absolute() {
        binary.to_owned()
    } else {
        env::current_dir().unwrap_or_default().join(binary)
    };
    if dx_path::manifest_beside(&path).is_none()
        && let Some(tree) = dx_path::runfiles_dir_beside(&path)
    {
        return vec![(OsString::from("RUNFILES_DIR"), tree.into_os_string())];
    }
    vec![(
        OsString::from("RUNFILES_MANIFEST_FILE"),
        dx_path::manifest_for(&path).into_os_string(),
    )]
}

const ALWAYS_OWN_MANIFEST: &[&str] = &["pydoclint", "rst2html"];

fn resolves_launcher(tool_id: &str) -> bool {
    tool_id == "psscriptanalyzer"
}

fn reads_own_manifest(tool_id: &str) -> bool {
    ALWAYS_OWN_MANIFEST.contains(&tool_id)
}

fn javascript_manifest(binary: &Path) -> Option<(OsString, OsString)> {
    dx_path::manifest_beside(binary).map(|manifest| {
        (
            OsString::from("RUNFILES_MANIFEST_FILE"),
            manifest.into_os_string(),
        )
    })
}

fn launcher_env(tool_id: &str, binary: &Path) -> Vec<(OsString, OsString)> {
    if reads_own_manifest(tool_id) {
        return own_runfiles_env(binary);
    }
    if launch::policy_for(tool_id) == launch::RunfilesPolicy::OwnManifest {
        return javascript_manifest(binary).into_iter().collect();
    }
    Vec::new()
}

const UNIX_WRAPPER_SHEBANG: &str = "#!/bin/sh\n";

fn unix_wrapper(binary: &str, args: &[String], env: &[(String, String)]) -> String {
    use dx_process_core::shell::quote;
    let mut out = String::from(UNIX_WRAPPER_SHEBANG);
    for (key, value) in env {
        out.push_str(&format!("{key}={}\nexport {key}\n", quote(value)));
    }
    out.push_str("unset PATH\n");
    out.push_str(&format!("exec {}", quote(binary)));
    for arg in args {
        out.push_str(&format!(" {}", quote(arg)));
    }
    out.push_str(" \"$@\"\n");
    out
}

fn windows_wrapper(
    binary: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<String, String> {
    let bad = |text: &str| {
        text.chars()
            .any(|c| matches!(c, '%' | '"' | '^' | '!' | '\n' | '\r'))
    };
    let mut out = String::from("@echo off\r\n");
    for (key, value) in env {
        if bad(key) || bad(value) {
            return Err(format!("unsafe character in {key} value"));
        }
        out.push_str(&format!("set \"{key}={value}\"\r\n"));
    }
    if bad(binary) {
        return Err("unsafe character in launcher path".to_owned());
    }
    out.push_str("set \"PATH=\"\r\n");
    out.push_str(&format!("\"{binary}\""));
    for arg in args {
        if bad(arg) || arg.is_empty() || arg.contains([' ', '\t']) {
            return Err(format!("unsafe wrapper argument {arg:?}"));
        }
        out.push_str(&format!(" {arg}"));
    }
    out.push_str(" %*\r\n");
    Ok(out)
}

fn write_path_wrapper(
    dir: &Path,
    tool: &PathTool,
    env: &[(OsString, OsString)],
) -> Result<(), String> {
    let name = tool.name.as_str();
    let env: Vec<(String, String)> = env
        .iter()
        .map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        })
        .collect();
    let binary = tool.binary.to_string_lossy();
    if cfg!(windows) {
        let body = windows_wrapper(&binary, &tool.args, &env)?;
        fs::write(dir.join(format!("{name}.cmd")), body).map_err(|err| err.to_string())
    } else {
        let path = dir.join(name);
        fs::write(&path, unix_wrapper(&binary, &tool.args, &env)).map_err(|err| err.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&path, Permissions::from_mode(0o755))
                .map_err(|err| err.to_string())?;
        }
        Ok(())
    }
}

fn execution(tool_id: &str, detail: String) -> RunnerError {
    RunnerError::ToolExecution {
        tool_id: tool_id.to_owned(),
        detail,
    }
}

fn dependency_failure(
    tool_id: &str,
    what: &str,
    resolve_pairs: &[(String, PathBuf)],
    reported: &[String],
) -> RunnerError {
    let mut names: Vec<String> = resolve_pairs
        .iter()
        .filter(|(_, absolute)| {
            reported
                .iter()
                .any(|r| r.as_str() == absolute.to_string_lossy())
        })
        .map(|(workspace, _)| workspace.clone())
        .collect();
    names.sort();
    names.dedup();
    execution(tool_id, format!("{what}: {}", names.join(", ")))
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
    result.map_err(|err| match err {
        ParseError::Incomplete { tool: _, detail: _ } => execution(tool_id, err.to_string()),
        other @ (ParseError::Json { tool: _, detail: _ }
        | ParseError::Shape { tool: _, detail: _ }
        | ParseError::UnknownFile { tool: _, path: _ }
        | ParseError::ValeConfig { detail: _ }
        | ParseError::TooLarge {
            tool: _,
            bytes: _,
            limit: _,
        }) => RunnerError::ToolOutput {
            tool_id: tool_id.to_owned(),
            detail: other.to_string(),
        },
    })
}

fn with_stderr(err: RunnerError, stderr: &[u8]) -> RunnerError {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text.trim().lines().collect();
    let tail = lines
        .get(lines.len().saturating_sub(20)..)
        .unwrap_or_default()
        .join("\n");
    let already = matches!(&err,
        RunnerError::ToolOutput { detail, tool_id: _ } | RunnerError::ToolExecution { detail, tool_id: _ }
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
        | RunnerError::UnknownCapability { capability: _ }
        | RunnerError::EmptyStages
        | RunnerError::EmptyToolId { stage: _ }
        | RunnerError::UnknownTool { tool_id: _ }
        | RunnerError::EmptyClassIds { stage: _ }
        | RunnerError::EmptyStageSources { stage: _ }
        | RunnerError::DuplicateFile { path: _ }
        | RunnerError::InvalidUtf8 { path: _, reason: _ }
        | RunnerError::MissingFile { path: _ }
        | RunnerError::UnplaceableFinding {
            tool_id: _,
            detail: _,
        }) => other,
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

fn fresh_scratch(parent: &Path, tool_id: &str) -> Result<Scratch, RunnerError> {
    Scratch::create(parent).map_err(|err| execution(tool_id, format!("scratch: {err}")))
}

fn write_all(scratch: &Scratch, tool_id: &str, mirrors: &[MirrorFile]) -> Result<(), RunnerError> {
    scratch
        .materialize(mirrors)
        .map(|_| ())
        .map_err(|err| execution(tool_id, format!("materialize: {err}")))
}

fn cleaned<T>(tool_id: &str, scratch: Scratch, value: T) -> Result<T, RunnerError> {
    scratch
        .close()
        .map_err(|err| execution(tool_id, format!("scratch cleanup: {err}")))?;
    Ok(value)
}

fn hint_dir<'a>(config_rel: Option<&'a str>, cwd_rel: &'a str) -> Option<&'a str> {
    config_rel.map(|_| cwd_rel)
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

impl RealBackend {
    /// New.
    #[must_use]
    #[inline]
    pub fn new(tools: BTreeMap<String, RealTool>, scratch_parent: PathBuf) -> Self {
        Self {
            tools,
            scratch_parent,
            spawn: real_spawn,
            argv_limit: commands::native_argv_limit,
            shard: String::new(),
            unsafe_fixes: false,
            last_stderr: RefCell::new(Vec::new()),
        }
    }

    /// With unsafe fixes.
    #[must_use]
    #[inline]
    pub const fn with_unsafe_fixes(mut self, unsafe_fixes: bool) -> Self {
        self.unsafe_fixes = unsafe_fixes;
        self
    }

    /// With shard.
    #[must_use]
    #[inline]
    pub fn with_shard(mut self, shard: &str) -> Self {
        shard.clone_into(&mut self.shard);
        self
    }

    /// Located.
    #[inline]
    pub fn located(&self, err: RunnerError) -> RunnerError {
        let (RunnerError::ToolExecution { tool_id, detail }
        | RunnerError::ToolOutput { tool_id, detail }) = &err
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
        let mut detail = detail.clone();
        if !place.is_empty() {
            detail = format!("{detail} ({})", place.join(", "));
        }
        let err = match err {
            RunnerError::ToolExecution { tool_id, detail: _ } => {
                RunnerError::ToolExecution { tool_id, detail }
            }
            RunnerError::ToolOutput { tool_id, detail: _ } => {
                RunnerError::ToolOutput { tool_id, detail }
            }
            other @ (RunnerError::EmptyProducer
            | RunnerError::UnknownCapability { capability: _ }
            | RunnerError::EmptyStages
            | RunnerError::EmptyToolId { stage: _ }
            | RunnerError::UnknownTool { tool_id: _ }
            | RunnerError::EmptyClassIds { stage: _ }
            | RunnerError::EmptyStageSources { stage: _ }
            | RunnerError::DuplicateFile { path: _ }
            | RunnerError::InvalidUtf8 { path: _, reason: _ }
            | RunnerError::MissingFile { path: _ }
            | RunnerError::UnplaceableFinding {
                tool_id: _,
                detail: _,
            }) => other,
        };
        with_stderr(err, &self.last_stderr.borrow())
    }

    /// Supports.
    #[inline]
    pub fn supports(&self, tool_id: &str) -> bool {
        self.tools.contains_key(tool_id)
    }

    fn tool(&self, tool_id: &str) -> Result<&RealTool, RunnerError> {
        self.tools
            .get(tool_id)
            .ok_or_else(|| RunnerError::UnknownTool {
                tool_id: tool_id.to_owned(),
            })
    }

    fn run(
        &self,
        tool_id: &str,
        tool: &RealTool,
        invocation: &Invocation,
        scratch: &Scratch,
    ) -> Result<ChildOutput, RunnerError> {
        self.last_stderr.borrow_mut().clear();
        let cwd = scratch.root().join(&invocation.cwd_rel);
        let mut env = base_env(tool_id, tool, scratch)?;
        let socket_dir = if cfg!(unix) && (tool_id == "terraform" || tool_id == "tflint") {
            let short = short_socket_dir()
                .map_err(|err| execution(tool_id, format!("socket dir: {err}")))?;
            for (key, value) in &mut env {
                if key == "TMPDIR" || key == "TEMP" || key == "TMP" {
                    short.path().as_os_str().clone_into(value);
                }
            }
            Some(short)
        } else {
            None
        };
        tool_specific_env(tool_id, tool, invocation, scratch, &mut env)?;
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
        let out = (self.spawn)(&argv, &cwd, &env)
            .map_err(|err| execution(tool_id, format!("spawn: {err}")));
        drop(socket_dir);
        let out = out?;
        self.last_stderr.borrow_mut().clone_from(&out.stderr);
        Ok(out)
    }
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
    let ambient: Vec<(OsString, OsString)> = env::vars_os().collect();
    let mut env = exec::hermetic_env(scratch.root(), &extra, &ambient);
    env.extend(launcher_env(tool_id, &tool.binary));
    if !tool.path_tools.is_empty() {
        let dir = scratch.root().join(PATH_TOOLS_DIR_REL);
        fs::create_dir_all(&dir)
            .map_err(|err| execution(tool_id, format!("path tools dir: {err}")))?;
        for helper in &tool.path_tools {
            let wrapper_env = launcher_env(&helper.name, &helper.binary);
            write_path_wrapper(&dir, helper, &wrapper_env)
                .map_err(|err| execution(tool_id, format!("path tool {}: {err}", helper.name)))?;
        }
        env.retain(|(key, _)| !key.to_string_lossy().eq_ignore_ascii_case("PATH"));
        env.push((OsString::from("PATH"), dir.into_os_string()));
    }
    if tool_id == "terraform" {
        env.retain(|(key, _)| {
            let key = key.to_string_lossy();
            key != TERRAFORM_PLUGIN_DIRS_ENV
                && key != "TF_DATA_DIR"
                && key != "TF_PLUGIN_CACHE_DIR"
                && !key.starts_with("TF_CLI_ARGS")
                && key != "TF_CLI_CONFIG_FILE"
        });
        let config = scratch.root().join(TERRAFORM_CLI_CONFIG_REL);
        if let Some(parent) = config.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| execution(tool_id, format!("terraform state dir: {err}")))?;
        }
        fs::write(&config, b"")
            .map_err(|err| execution(tool_id, format!("terraform cli config: {err}")))?;
        env.push((
            OsString::from("TF_CLI_CONFIG_FILE"),
            config.into_os_string(),
        ));
        env.push((OsString::from("TF_IN_AUTOMATION"), OsString::from("1")));
        env.push((OsString::from("CHECKPOINT_DISABLE"), OsString::from("1")));
    }
    if tool_id == "tflint" {
        let plugins = scratch.root().join(TFLINT_PLUGIN_DIR_REL);
        fs::create_dir_all(&plugins)
            .map_err(|err| execution(tool_id, format!("plugin dir: {err}")))?;
        env.retain(|(key, _)| key != "TFLINT_CONFIG_FILE");
        env.push((
            OsString::from("TFLINT_PLUGIN_DIR"),
            plugins.into_os_string(),
        ));
        env.push((OsString::from("TFLINT_LOG"), OsString::new()));
    }
    Ok(env)
}

fn tool_specific_env(
    tool_id: &str,
    tool: &RealTool,
    invocation: &Invocation,
    scratch: &Scratch,
    env: &mut Vec<(OsString, OsString)>,
) -> Result<(), RunnerError> {
    let bicep_argv0 = invocation.argv.first().map(Path::new);
    let runs_bicep = tool_id == "bicep"
        || tool
            .path_tools
            .iter()
            .any(|helper| helper.name == "bicep" && bicep_argv0 == Some(helper.binary.as_path()));
    if runs_bicep {
        let home = scratch.root().join(BICEP_HOME_REL);
        fs::create_dir_all(&home)
            .map_err(|err| execution(tool_id, format!("bicep home: {err}")))?;
        env.retain(|(key, _)| {
            !["HOME", "USERPROFILE", "DOTNET_BUNDLE_EXTRACT_BASE_DIR"]
                .iter()
                .any(|name| key.to_string_lossy().eq_ignore_ascii_case(name))
        });
        env.push((OsString::from("HOME"), home.clone().into_os_string()));
        env.push((OsString::from("USERPROFILE"), home.clone().into_os_string()));
        env.push((
            OsString::from("DOTNET_BUNDLE_EXTRACT_BASE_DIR"),
            home.join("extract").into_os_string(),
        ));
        for (key, value) in [
            ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
            ("DOTNET_NOLOGO", "1"),
            ("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "1"),
        ] {
            env.push((OsString::from(key), OsString::from(value)));
        }
    }
    if tool_id == "buf" {
        let cache = scratch.root().join(BUF_CACHE_REL);
        fs::create_dir_all(&cache)
            .map_err(|err| execution(tool_id, format!("buf cache: {err}")))?;
        env.retain(|(key, _)| !key.to_string_lossy().eq_ignore_ascii_case("BUF_CACHE_DIR"));
        env.push((OsString::from("BUF_CACHE_DIR"), cache.into_os_string()));
    }
    if tool_id == "latexindent" {
        let home = scratch.root().join(LATEXINDENT_HOME_REL);
        fs::create_dir_all(&home)
            .map_err(|err| execution(tool_id, format!("latexindent home: {err}")))?;
        for name in ["HOME", "USERPROFILE"] {
            env.retain(|(key, _)| !key.to_string_lossy().eq_ignore_ascii_case(name));
            env.push((OsString::from(name), home.clone().into_os_string()));
        }
        if cfg!(windows) {
            env.push((OsString::from("LC_ALL"), OsString::from("C")));
            env.push((
                OsString::from("PAR_GLOBAL_TEMP"),
                latexindent_par_dir(tool_id, scratch)?.into_os_string(),
            ));
        }
    }
    if tool_id == "chktex" {
        env.retain(|(key, _)| !key.to_string_lossy().eq_ignore_ascii_case("TEXMFCNF"));
        env.push((
            OsString::from("TEXMFCNF"),
            chktex_texmfcnf(tool_id, &tool.binary)?.into_os_string(),
        ));
    }
    tool_quirk_env(tool_id, scratch, env);
    Ok(())
}

fn chktex_texmfcnf(tool_id: &str, binary: &Path) -> Result<PathBuf, RunnerError> {
    let binary = if binary.is_absolute() {
        binary.to_owned()
    } else {
        env::current_dir()
            .map_err(|err| execution(tool_id, format!("current dir: {err}")))?
            .join(binary)
    };
    let root = binary.ancestors().nth(3).ok_or_else(|| {
        execution(
            tool_id,
            format!("{} is not in a TeX Live bin dir", binary.display()),
        )
    })?;
    Ok(root.join("texmf-dist").join("web2c"))
}

fn latexindent_par_dir(tool_id: &str, scratch: &Scratch) -> Result<PathBuf, RunnerError> {
    let parent = scratch
        .root()
        .parent()
        .ok_or_else(|| execution(tool_id, "scratch has no parent".to_owned()))?;
    let dir = parent.join(LATEXINDENT_PAR_DIR);
    fs::create_dir_all(&dir)
        .map_err(|err| execution(tool_id, format!("latexindent par dir: {err}")))?;
    Ok(dir)
}

fn tool_quirk_env(tool_id: &str, scratch: &Scratch, env: &mut Vec<(OsString, OsString)>) {
    if tool_id == "pkl_lsp" {
        let home = scratch.root().join(PKL_LSP_HOME_REL);
        for name in ["USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
            env.retain(|(key, _)| !key.to_string_lossy().eq_ignore_ascii_case(name));
            env.push((OsString::from(name), home.clone().into_os_string()));
        }
        if let Some(root) = env::var_os("SystemRoot") {
            env.retain(|(key, _)| !key.to_string_lossy().eq_ignore_ascii_case("PATH"));
            env.push((
                OsString::from("PATH"),
                Path::new(&root).join("System32").into_os_string(),
            ));
        }
    }
    if tool_id == "dialyzer" {
        // The Windows erlexec stops with "No PATH variable (!)" when PATH is unset.
        if let Some(root) = env::var_os("SystemRoot") {
            env.retain(|(key, _)| !key.to_string_lossy().eq_ignore_ascii_case("PATH"));
            env.push((
                OsString::from("PATH"),
                Path::new(&root).join("System32").into_os_string(),
            ));
        }
    }
    if tool_id == "zanuda" {
        let cwd = env::current_dir().unwrap_or_default();
        for (key, value) in env.iter_mut() {
            if key == "OCAMLLIB" && Path::new(value.as_os_str()).is_relative() {
                *value = cwd.join(&*value).into_os_string();
            }
        }
    }
    if tool_id == "typstyle" || tool_id == "prettier" {
        env.push((OsString::from("NO_COLOR"), OsString::from("1")));
    }
    if tool_id == "tombi" {
        env.push((OsString::from("NO_COLOR"), OsString::from("1")));
        env.push((
            OsString::from("TOMBI_CACHE_HOME"),
            scratch.root().join(TOMBI_CACHE_REL).into_os_string(),
        ));
    }
    if tool_id == "docstrfmt" {
        env.push((OsString::from("PYTHONUTF8"), OsString::from("1")));
    }
    if tool_id == "mbake" {
        env.push((OsString::from("NO_COLOR"), OsString::from("1")));
        env.push((OsString::from("TERM"), OsString::from("dumb")));
        env.push((OsString::from("COLUMNS"), OsString::from("100000")));
    }
    if tool_id == "cue" {
        let state = scratch.root().join(CUE_STATE_REL);
        env.push((
            OsString::from("CUE_CACHE_DIR"),
            state.join("cache").into_os_string(),
        ));
        env.push((
            OsString::from("CUE_CONFIG_DIR"),
            state.join("config").into_os_string(),
        ));
    }
    if tool_id == "dart" {
        env.push((
            OsString::from("DART_SUPPRESS_ANALYTICS"),
            OsString::from("true"),
        ));
    }
    if tool_id == "redocly" {
        env.push((OsString::from("REDOCLY_TELEMETRY"), OsString::from("off")));
        env.push((
            OsString::from("REDOCLY_SUPPRESS_UPDATE_NOTICE"),
            OsString::from("true"),
        ));
    }
}

struct SocketDir(PathBuf);

impl SocketDir {
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for SocketDir {
    fn drop(&mut self) {
        dx_atomic_fs::discard_dir(&self.0);
    }
}

#[expect(
    clippy::create_dir,
    reason = "a fresh socket dir must not already exist"
)]
fn short_socket_dir() -> io::Result<SocketDir> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let base = if Path::new("/tmp").is_dir() {
        PathBuf::from("/tmp")
    } else {
        env::temp_dir()
    };
    loop {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = base.join(format!("dxtfl-{}-{n}", process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(SocketDir(dir)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
}

fn spawn_argv(tool_id: &str, invocation: &Invocation) -> Vec<OsString> {
    let mut argv = absolute_argv(&invocation.argv);
    if resolves_launcher(tool_id)
        && let Some(first) = argv.first_mut()
        && let Ok(real) = fs::canonicalize(&*first)
    {
        *first = real.into_os_string();
    }
    argv
}

fn has_extension(path: impl AsRef<Path>, extension: &str) -> bool {
    path.as_ref()
        .extension()
        .is_some_and(|found| found == extension)
}

mod bicep;
mod cfn_lint;
mod check;
mod cmakelint;
mod config_tools;
mod delegated;
mod helm;
mod jvm;
mod kubeconform;
mod native;
mod pipeline;
mod python;
mod redocly;
mod rustfmt;
mod schema;
mod scripting;
mod single_run;
mod sqlfluff;
mod staging;
mod web;
mod weeder;

pub use pipeline::run_real_pipeline_with_resolve;
#[cfg(test)]
pub use pipeline::{run_real_pipeline, run_real_pipeline_with_siblings};
use std::cell::RefCell;
use std::env;
use std::fs;
use std::fs::Permissions;
use std::process;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

#[path = "real_fix.rs"]
mod real_fix;

#[cfg(test)]
#[path = "real_core.rs"]
mod real_core;
#[cfg(test)]
#[path = "real_delegated.rs"]
mod real_delegated;
#[cfg(test)]
#[path = "real_fixtures.rs"]
mod real_fixtures;
#[cfg(test)]
#[path = "real_helm.rs"]
mod real_helm;
#[cfg(test)]
#[path = "real_tools.rs"]
mod real_tools;
#[cfg(test)]
#[path = "real_weeder.rs"]
mod real_weeder;

#[cfg(test)]
mod tests {
    use super::{
        ALWAYS_OWN_MANIFEST, REAL_TOOLS, absolute_argv, javascript_manifest, launcher_env,
        own_runfiles_env, parsed, reads_own_manifest, resolves_launcher, spawn_argv,
    };
    use crate::RunnerError;
    use quality_adapter::launch::{RunfilesPolicy, policy_for};
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    fn out(scratch: &dx_test_scratch::TempDir) -> PathBuf {
        scratch.path().join("out")
    }

    use quality_adapter::parsers::ParseError;
    use std::fs;
    use std::fs::Permissions;
    use std::process::Command;

    #[test]
    fn incomplete_analysis_is_a_tool_execution_failure() {
        for tool in ["buf", "fantomas", "roslyn", "sarif"] {
            let err = parsed::<()>(
                tool,
                Err(ParseError::Incomplete {
                    tool: "tool",
                    detail: "import failed".to_owned(),
                }),
            )
            .expect_err("incomplete fails");
            assert!(
                matches!(
                    err,
                    RunnerError::ToolExecution {
                        tool_id: _,
                        detail: _
                    }
                ),
                "{err}"
            );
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
                tool: "taplo",
                detail: "bad".to_owned(),
            }),
        )
        .expect_err("json fails");
        assert!(
            matches!(
                err,
                RunnerError::ToolOutput {
                    tool_id: _,
                    detail: _
                }
            ),
            "{err}"
        );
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
        let stderr = (1_i32..=25_i32).fold(String::new(), |mut text, n| {
            writeln!(text, "line {n}").unwrap();
            text
        });
        let RunnerError::ToolOutput { detail, tool_id: _ } =
            super::with_stderr(error(), stderr.as_bytes())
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
        let scratch = dx_test_scratch::scratch("real-out").unwrap();
        let already = [out(&scratch).join("bin").join("tool").into_os_string()];
        assert_eq!(absolute_argv(&already)[0], already[0]);
        assert_eq!(absolute_argv(&[]), [] as [OsString; 0]);
    }

    #[test]
    fn spawn_argv_makes_the_binary_absolute() {
        let invocation = Invocation {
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
        let scratch = dx_test_scratch::scratch("real-out").unwrap();
        let binary = out(&scratch).join("bin").join("pydoclint");
        let env = own_runfiles_env(&binary);
        assert_eq!(
            env,
            vec![(
                OsString::from("RUNFILES_MANIFEST_FILE"),
                OsString::from(format!("{}.runfiles_manifest", dx_path::native(&binary)))
            )]
        );
    }

    #[test]
    fn a_windows_launcher_keeps_its_own_suffix() {
        let scratch = dx_test_scratch::scratch("real-out").unwrap();
        for name in ["prettier_/prettier.bat", "prettier.exe"] {
            let binary = out(&scratch).join("bin").join(name);
            let env = own_runfiles_env(&binary);
            assert_eq!(
                env,
                vec![(
                    OsString::from("RUNFILES_MANIFEST_FILE"),
                    OsString::from(format!("{}.runfiles_manifest", dx_path::native(&binary)))
                )]
            );
        }
    }

    #[test]
    fn a_launcher_without_a_manifest_gets_its_runfiles_tree() {
        let scratch = dx_test_scratch::scratch("real-out").unwrap();
        let binary = out(&scratch).join("bin").join("rst2html");
        let tree = out(&scratch).join("bin").join("rst2html.runfiles");
        fs::create_dir_all(tree.join("_main")).expect("runfiles tree");
        let env = launcher_env("rst2html", &binary);
        assert_eq!(
            env,
            vec![(OsString::from("RUNFILES_DIR"), tree.into_os_string())]
        );
    }

    #[test]
    fn a_manifest_wins_over_the_tree() {
        let scratch = dx_test_scratch::scratch("real-out").unwrap();
        let binary = out(&scratch).join("bin").join("rst2html");
        fs::create_dir_all(out(&scratch).join("bin").join("rst2html.runfiles"))
            .expect("runfiles tree");
        let manifest = format!("{}.runfiles_manifest", binary.display());
        fs::write(&manifest, "").expect("wrote manifest");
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
        let dir = tempfile::TempDir::new().expect("tempdir");
        let bare = dir.path().join("prettier");
        let named = format!("{}.runfiles_manifest", bare.display());
        fs::write(&named, "").expect("wrote manifest");
        assert_eq!(
            own_runfiles_env(&dir.path().join("prettier.bat")),
            vec![(
                OsString::from("RUNFILES_MANIFEST_FILE"),
                OsString::from(named)
            )]
        );
    }

    #[test]
    fn python_tools_read_their_own_manifest_everywhere() {
        {
            let tool_id = "pydoclint";
            assert!(reads_own_manifest(tool_id), "{tool_id}");
        }
    }

    #[test]
    fn unix_shims_export_env_then_exec_the_quoted_launcher() {
        let body = super::unix_wrapper(
            "/w/it's/bin",
            &[],
            &[("RUNFILES_MANIFEST_FILE".to_owned(), "/w/m".to_owned())],
        );
        assert_eq!(
            body.strip_prefix(super::UNIX_WRAPPER_SHEBANG),
            Some(
                "RUNFILES_MANIFEST_FILE='/w/m'\nexport RUNFILES_MANIFEST_FILE\nunset PATH\nexec '/w/it'\\''s/bin' \"$@\"\n"
            )
        );
    }

    #[test]
    fn unix_shims_pass_quoted_leading_args_before_the_callers() {
        let body = super::unix_wrapper("/w/dx", &["buf_diff".to_owned(), "a b".to_owned()], &[]);
        assert_eq!(
            body.strip_prefix(super::UNIX_WRAPPER_SHEBANG),
            Some("unset PATH\nexec '/w/dx' 'buf_diff' 'a b' \"$@\"\n")
        );
    }

    #[test]
    fn windows_shims_use_crlf_and_refuse_cmd_metacharacters() {
        let body =
            super::windows_wrapper("C:\\t\\bin.bat", &[], &[("K".to_owned(), "V".to_owned())])
                .expect("wrapper");
        assert_eq!(
            body,
            "@echo off\r\nset \"K=V\"\r\nset \"PATH=\"\r\n\"C:\\t\\bin.bat\" %*\r\n"
        );
        for bad in ["a%b", "a\"b", "a^b", "a!b", "a\nb"] {
            assert!(super::windows_wrapper(bad, &[], &[]).is_err(), "{bad}");
        }
    }

    #[test]
    fn windows_shims_pass_leading_args_and_refuse_ones_cmd_would_split() {
        let body =
            super::windows_wrapper("C:\\dx.exe", &["buf_diff".to_owned()], &[]).expect("wrapper");
        assert_eq!(
            body,
            "@echo off\r\nset \"PATH=\"\r\n\"C:\\dx.exe\" buf_diff %*\r\n"
        );
        for bad in ["a b", "", "a%b", "a\tb"] {
            assert!(
                super::windows_wrapper("C:\\dx.exe", &[bad.to_owned()], &[]).is_err(),
                "{bad:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_path_wrapper_runs_the_launcher_with_its_env() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().expect("dir");
        let launcher = dir.path().join("fake");
        fs::write(&launcher, "#!/bin/sh\necho \"$1:$K\"\n").expect("write");
        fs::set_permissions(&launcher, Permissions::from_mode(0o755)).expect("mode");
        let helper = |name: &str, args: &[&str]| super::PathTool {
            name: name.to_owned(),
            binary: launcher.clone(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        };
        let env = [(OsString::from("K"), OsString::from("v"))];
        super::write_path_wrapper(dir.path(), &helper("rst2html", &[]), &env).expect("wrapper");
        let out = Command::new(dir.path().join("rst2html"))
            .arg("arg")
            .output()
            .expect("run");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "arg:v\n");
        super::write_path_wrapper(dir.path(), &helper("diff", &["buf_diff"]), &env)
            .expect("wrapper");
        let out = Command::new(dir.path().join("diff"))
            .arg("arg")
            .output()
            .expect("run");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "buf_diff:v\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_wrapper_lets_env_shebang_launchers_find_their_interpreter() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().expect("dir");
        let launcher = dir.path().join("fake");
        fs::write(&launcher, "#!/usr/bin/env sh\necho ok\n").expect("write");
        fs::set_permissions(&launcher, Permissions::from_mode(0o755)).expect("mode");
        let helper = super::PathTool {
            name: "tool".to_owned(),
            binary: launcher,
            args: Vec::new(),
        };
        super::write_path_wrapper(dir.path(), &helper, &[]).expect("wrapper");
        let body = fs::read_to_string(dir.path().join("tool")).expect("read");
        assert!(body.contains("unset PATH\n"), "{body}");
        let out = Command::new(dir.path().join("tool"))
            .env("PATH", dir.path())
            .output()
            .expect("run");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "ok\n");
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
    fn javascript_tools_resolve_to_their_own_manifest() {
        for tool_id in [
            "eslint",
            "gplint",
            "graphql_eslint",
            "prettier",
            "redocly",
            "remark",
            "stylelint",
        ] {
            assert_eq!(
                policy_for(tool_id),
                RunfilesPolicy::OwnManifest,
                "{tool_id}"
            );
        }
    }

    #[test]
    fn a_javascript_manifest_is_taken_only_when_it_exists() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let binary = dir.path().join("prettier");
        assert_eq!(javascript_manifest(&binary), None);
        let named = dir.path().join("prettier.runfiles_manifest");
        fs::write(&named, "").expect("wrote manifest");
        assert_eq!(
            javascript_manifest(&binary),
            Some((
                OsString::from("RUNFILES_MANIFEST_FILE"),
                named.into_os_string()
            ))
        );
    }

    #[test]
    fn one_tool_has_one_reason_to_read_its_manifest() {
        for tool_id in ALWAYS_OWN_MANIFEST {
            assert_eq!(policy_for(tool_id), RunfilesPolicy::Inherit, "{tool_id}");
        }
        for tool_id in [
            "eslint",
            "gplint",
            "graphql_eslint",
            "prettier",
            "redocly",
            "remark",
            "stylelint",
        ] {
            assert!(!reads_own_manifest(tool_id), "{tool_id}");
        }
    }

    #[test]
    fn a_tool_that_finds_its_own_tree_is_left_alone() {
        for tool_id in ["buildifier", "biome"] {
            assert!(!reads_own_manifest(tool_id));
            assert_eq!(policy_for(tool_id), RunfilesPolicy::Inherit);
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
}
