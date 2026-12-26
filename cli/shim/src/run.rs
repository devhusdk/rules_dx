use core::fmt::Arguments;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use dx_error::stdio::write_line;

use crate::fetch::{self, Request};
use crate::head::{self, SharedBuild};
use crate::module;
use crate::own;
use crate::pin;
use crate::protocol::{self, LaunchError, Platform, Route, VersionSource};
use dx_error::stdio;
use dx_families::DX;
use dx_output::defaults::{DX_OUTPUT_ENV, env_string};
use dx_output::{OutputError, write_event};
use dx_path::host::Os;
use dx_path::state::{quality_set_option, quality_set_path, read_quality_set};
use dx_process::rc::{self, BazelRcPolicy};
use dx_process::slot_pool::{Lane, worktree_lane};
use dx_worktree::pool::lease_for_dir;
use std::env;
use std::io;
use std::io::ErrorKind;
use std::process::Command;

pub(crate) enum Launch {
    Bazel { own: bool },
    Release(Resolved),
}

pub(crate) struct Resolved {
    bin: PathBuf,
    platform: Platform,
    sha256: String,
    source: VersionSource,
    version: String,
}

impl Resolved {
    pub(crate) fn bin(&self) -> &Path {
        &self.bin
    }

    pub(crate) const fn platform(&self) -> Platform {
        self.platform
    }
}

pub(crate) fn resolve(
    env_get: protocol::EnvGet<'_>,
    cwd: &Path,
    own_sha256: Option<&str>,
) -> Result<Launch, LaunchError> {
    resolve_on(env_get, cwd, protocol::host_platform(), own_sha256)
}

pub(crate) fn resolve_on(
    env_get: protocol::EnvGet<'_>,
    cwd: &Path,
    host: (&str, &str),
    own_sha256: Option<&str>,
) -> Result<Launch, LaunchError> {
    let supported = |version: &str, (os, arch): (&str, &str)| {
        protocol::platform(os, arch)
            .ok_or_else(|| protocol::unsupported_platform(version, os, arch))
    };
    let (version, source, platform, sha256) = match protocol::resolve_version(env_get, cwd)? {
        Route::Bazel { own } => return Ok(Launch::Bazel { own }),
        Route::Env(version) => {
            let platform = supported(&version, host)?;
            let sha256 = pin::from_env(env_get, &version, &protocol::asset_name(platform))?;
            (version, VersionSource::Env, platform, sha256)
        }
        Route::Module { version } => {
            let platform = supported(&version, host)?;
            let asset = protocol::asset_name(platform);
            let pinned = match protocol::find_module_file(cwd) {
                Some(module) => pin::from_lock(&module, &version, &asset)?,
                None => None,
            };
            let Some(sha256) = pinned else {
                return Ok(Launch::Bazel { own: false });
            };
            (version, VersionSource::ModuleBazel, platform, sha256)
        }
        Route::Shim => {
            let version = protocol::SHIM_VERSION.to_owned();
            let platform = supported(&version, (env::consts::OS, env::consts::ARCH))?;
            let sha256 = own_sha256.and_then(pin::parse).ok_or_else(|| {
                LaunchError::failure(
                    "this shim is not from a release, so it cannot check a dx to run outside a workspace; run dx in a workspace, or install dx-shim from https://github.com/devhusdk/rules_dx/releases",
                )
            })?;
            (version, VersionSource::Shim, platform, sha256)
        }
    };
    let root = cache_dir(env_get, platform.os)?;
    let bin = protocol::bin_path(&root, &version, platform);
    Ok(Launch::Release(Resolved {
        bin,
        platform,
        sha256,
        source,
        version,
    }))
}

fn cache_dir(env_get: protocol::EnvGet<'_>, os: Os) -> Result<PathBuf, LaunchError> {
    protocol::cache_root(env_get, os)?.ok_or_else(|| {
        LaunchError::failure(format!(
            "{} is not set; set DX_CACHE_DIR",
            dx_host_env::home_var(os)
        ))
    })
}

pub(crate) fn fetch(
    env_get: protocol::EnvGet<'_>,
    resolved: &Resolved,
) -> Result<PathBuf, LaunchError> {
    if fetch::cached(resolved.bin(), &resolved.sha256)? {
        return Ok(resolved.bin().to_path_buf());
    }
    let base = protocol::release_base(env_get)?;
    let asset = protocol::asset_name(resolved.platform());
    let url = protocol::release_url(&base, &resolved.version, &asset);
    fetch::install(&Request::new(
        &resolved.version,
        &asset,
        &url,
        resolved.bin(),
        &resolved.sha256,
    ))
}

fn env_get(name: &str) -> Option<OsString> {
    env::var_os(name)
}

#[inline]
#[must_use]
pub fn main(args: Vec<OsString>, own_sha256: Option<&str>) -> i32 {
    let json = wants_json(&args, &|name| env::var(name).ok(), dx_process::is_ci());
    match run(args, own_sha256) {
        Ok(code) => code,
        Err(error) => {
            stdio::eprint_line(format_args!("{error}"));
            if json && let Err(unwritten) = print_events(&error, &mut io::stdout().lock()) {
                stdio::eprint_line(format_args!("{unwritten}"));
            }
            error.code
        }
    }
}

fn run(args: Vec<OsString>, own_sha256: Option<&str>) -> Result<i32, LaunchError> {
    if let Some((first, rest)) = args.split_first()
        && first == "shim"
    {
        return shim_command(rest, own_sha256);
    }
    let cwd = env::current_dir().map_err(|error| {
        LaunchError::failure(format!("cannot read the current directory: {error}"))
    })?;
    match resolve(&env_get, &cwd, own_sha256)? {
        Launch::Bazel { own } => {
            let module_file = protocol::find_module_file(&cwd);
            let root = module_file.as_deref().and_then(Path::parent);
            if own
                && let Some(module_file) = &module_file
                && let Some(root) = root
            {
                if asks_version(&args)
                    && head::is_slot(root)
                    && let Some(version) = module::own_version(module_file)?
                {
                    emit(&mut io::stdout().lock(), format_args!("dx {version}"))?;
                    return Ok(0);
                }
                if command(&args).is_some_and(|name| name == "worktree")
                    && let Some(build) = SharedBuild::of(root, &cache_dir(&env_get, Os::host())?)
                {
                    return exec(&build.dx()?, args);
                }
            }
            from_source(own, root.unwrap_or(&cwd), args)
        }
        Launch::Release(resolved) => {
            let bin = fetch(&env_get, &resolved)?;
            exec(&bin, args)
        }
    }
}

fn print_events(error: &LaunchError, out: &mut dyn Write) -> Result<(), OutputError> {
    for event in error.events()? {
        write_event(out, &event)?;
    }
    Ok(())
}

fn wants_json(args: &[OsString], env_get: &dyn Fn(&str) -> Option<String>, is_ci: bool) -> bool {
    let words = args
        .iter()
        .map(|arg| arg.to_str().unwrap_or_default())
        .take_while(|word| *word != "--")
        .collect::<Vec<_>>();
    let flag = words.iter().enumerate().rev().find_map(|(at, word)| {
        if matches!(*word, "--output" | "-o") {
            return words.get(at.saturating_add(1)).copied();
        }
        word.strip_prefix("--output=").or_else(|| {
            let value = word.strip_prefix("-o")?;
            Some(value.strip_prefix('=').unwrap_or(value))
        })
    });
    if let Some(value) = flag {
        return value == "json";
    }
    if is_ci || asks_version(args) || command(args).is_none_or(|name| name == "shim") {
        return false;
    }
    env_string(env_get, DX_OUTPUT_ENV)
        .map_or_else(|| dx_process::is_agent(env_get), |value| value == "json")
}

fn asks_version(args: &[OsString]) -> bool {
    args.first()
        .is_some_and(|first| first == "--version" || first == "-V")
}

fn command(args: &[OsString]) -> Option<&OsString> {
    args.iter()
        .find(|arg| !arg.as_encoded_bytes().starts_with(b"-"))
}

fn emit(out: &mut dyn Write, text: Arguments<'_>) -> Result<(), LaunchError> {
    write_line(out, text)
        .map_err(|error| LaunchError::failure(format!("cannot write to stdout: {error}")))
}

fn emit_path(out: &mut dyn Write, label: &str, path: &Path) -> Result<(), LaunchError> {
    let mut bytes = label.as_bytes().to_vec();
    bytes.extend_from_slice(path.as_os_str().as_encoded_bytes());
    bytes.push(b'\n');
    match out.write_all(&bytes) {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => Err(LaunchError::failure(format!(
            "cannot write to stdout: {error}"
        ))),
        Ok(()) | Err(_) => Ok(()),
    }
}

fn shim_command(args: &[OsString], own_sha256: Option<&str>) -> Result<i32, LaunchError> {
    shim_command_to(args, own_sha256, &mut io::stdout().lock())
}

fn shim_command_to(
    args: &[OsString],
    own_sha256: Option<&str>,
    out: &mut dyn Write,
) -> Result<i32, LaunchError> {
    let command = args.first().map(|arg| arg.to_string_lossy().into_owned());
    match command.as_deref() {
        Some("version") if args.len() == 1 => {
            emit(out, format_args!("dx-shim {}", protocol::SHIM_VERSION))?;
            Ok(0)
        }
        Some("where") if args.len() == 1 => {
            let cwd = env::current_dir().map_err(|error| {
                LaunchError::failure(format!("cannot read the current directory: {error}"))
            })?;
            let Launch::Release(resolved) = resolve(&env_get, &cwd, own_sha256)? else {
                emit(out, format_args!("source: {}", VersionSource::Bazel))?;
                return Ok(0);
            };
            emit(out, format_args!("version: {}", resolved.version))?;
            emit(out, format_args!("source: {}", resolved.source))?;
            emit_path(out, "binary: ", resolved.bin())?;
            emit(
                out,
                format_args!(
                    "cached: {}",
                    if resolved.bin().is_file() {
                        "yes"
                    } else {
                        "no"
                    }
                ),
            )?;
            Ok(0)
        }
        Some(sub @ ("version" | "where")) => Err(LaunchError::usage(format!(
            "dx shim {sub} takes no arguments"
        ))),
        Some(sub) => Err(LaunchError::usage(format!(
            "unknown dx shim command '{sub}'; use dx shim version or dx shim where"
        ))),
        None => Err(LaunchError::usage(
            "dx shim needs a command: dx shim version or dx shim where",
        )),
    }
}

fn startup_args(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    lane: Option<Lane>,
) -> Vec<String> {
    let policy = BazelRcPolicy::from_env_in(env_get, workspace, read_file, lane);
    dx_process::startup_args(&policy, &[])
}

fn quality_options(workspace: &Path) -> Vec<String> {
    read_quality_set(&quality_set_path(workspace))
        .map(|families| quality_set_option(&families))
        .into_iter()
        .collect()
}

fn dx_label(workspace: &Path) -> Result<String, LaunchError> {
    dx_module_bazel::workspace_label(workspace, DX)
        .map_err(|error| LaunchError::failure(error.to_string()))
}

fn source_argv(
    startup: Vec<String>,
    options: Vec<String>,
    label: String,
    args: Vec<OsString>,
) -> Vec<OsString> {
    let mut full: Vec<OsString> = startup.into_iter().map(OsString::from).collect();
    full.push(OsString::from("run"));
    full.extend(options.into_iter().map(OsString::from));
    full.extend([label.into(), "--".into()]);
    full.extend(args);
    full
}

fn from_source(own: bool, workspace: &Path, args: Vec<OsString>) -> Result<i32, LaunchError> {
    if own {
        let bin = own::dx(workspace)?;
        return exec(&bin, args);
    }
    let env_get = |name: &str| env::var(name).ok();
    let lane = lease_for_dir(workspace).map(|_| worktree_lane(&env_get));
    let startup = startup_args(&env_get, workspace, &rc::read_file, lane);
    exec(
        Path::new("bazel"),
        source_argv(
            startup,
            quality_options(workspace),
            dx_label(workspace)?,
            args,
        ),
    )
}

#[cfg(unix)]
fn exec(bin: &Path, args: Vec<OsString>) -> Result<i32, LaunchError> {
    use std::os::unix::process::CommandExt as _;
    let error = Command::new(bin).args(args).env("DX_SHIM", "1").exec();
    Err(LaunchError::failure(format!(
        "cannot run {}: {error}",
        bin.display()
    )))
}

#[cfg(windows)]
fn exec(bin: &Path, args: Vec<OsString>) -> Result<i32, LaunchError> {
    use dx_os_sys::console::{CtrlEvent, CtrlHandler, add_handler};
    use dx_process_core::lifecycle::run_command_streamed;

    struct Swallow;

    impl CtrlHandler for Swallow {
        fn handle(_event: CtrlEvent) -> bool {
            true
        }
    }

    if let Err(err) = add_handler::<Swallow>() {
        stdio::eprint_line(format_args!(
            "dx: warning: cannot install the Ctrl-C handler: {err}"
        ));
    }
    let exit = run_command_streamed(Command::new(bin).args(args).env("DX_SHIM", "1"))
        .map_err(|error| LaunchError::failure(format!("cannot run {}: {error}", bin.display())))?;
    Ok(exit.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    #[test]
    fn a_missing_home_names_the_variable_of_each_os() {
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            let error = cache_dir(&|_| None, os).expect_err("no home");
            assert_eq!(
                error.to_string(),
                format!(
                    "dx: {} is not set; set DX_CACHE_DIR",
                    dx_host_env::home_var(os)
                )
            );
        }
    }

    #[test]
    fn the_shim_and_dx_launch_bazel_with_the_same_startup_options() {
        let env = |name: &str| (name == "HOME").then(|| "/home/dx".to_owned());
        let workspace = Path::new("/ws");
        let none = |_: &Path| None;
        for lane in [None, Some(worktree_lane(&env))] {
            let dx = BazelRcPolicy::from_env_in(&env, workspace, &none, lane).command_with(
                &[],
                "run",
                &[],
            );
            let shim = source_argv(
                startup_args(&env, workspace, &none, lane),
                Vec::new(),
                DX.to_owned(),
                Vec::new(),
            );
            let verb = dx.iter().position(|arg| arg == "run").expect("run verb");
            let want: Vec<OsString> = dx[1..verb].iter().map(OsString::from).collect();
            assert_eq!(shim[..verb - 1], want[..]);
            assert_eq!(shim[verb - 1], "run");
        }
    }

    #[test]
    fn the_shim_runs_dx_with_the_quality_set_dx_last_built() {
        let scratch = dx_test_scratch::tempdir("dx-shim-quality-");
        let workspace = scratch.path();
        assert_eq!(quality_options(workspace), Vec::<String>::new());
        let set = quality_set_path(workspace);
        std::fs::create_dir_all(set.parent().expect("local dir")).expect("local dir");
        std::fs::write(&set, "rust,text\n").expect("set");
        let options = quality_options(workspace);
        let flag = OsString::from(quality_set_option("rust,text"));
        let run = source_argv(
            Vec::new(),
            options,
            DX.to_owned(),
            vec![OsString::from("check")],
        );
        let verb = run.iter().position(|arg| arg == "run").expect("run verb");
        let dashes = run.iter().position(|arg| arg == "--").expect("dashes");
        assert!(run[verb..dashes].contains(&flag), "{run:?}");
    }

    #[test]
    fn bazel_runs_dx_under_the_name_the_workspace_gives_rules_dx() {
        for (extra, repo) in [("", "rules_dx"), ("repo_name = \"dx\",", "dx")] {
            let scratch = dx_test_scratch::tempdir("dx-shim-repo-");
            std::fs::write(
                scratch.path().join("MODULE.bazel"),
                format!("bazel_dep(\n    name = \"rules_dx\",\n    {extra}\n    version = \"1.2.3\",\n)\n"),
            )
            .expect("module");
            let label = dx_label(scratch.path()).expect("label");
            assert_eq!(label, DX.replace("rules_dx", repo));
        }
    }

    #[test]
    fn version_prints_the_shim_version() {
        let mut out = Vec::new();
        let code = shim_command_to(&["version".into()], None, &mut out).expect("version");
        assert_eq!(code, 0i32);
        assert_eq!(
            String::from_utf8(out).expect("utf-8"),
            format!("dx-shim {}\n", protocol::SHIM_VERSION)
        );
    }

    #[test]
    fn version_into_a_closed_pipe_succeeds() {
        let (reader, mut writer) = io::pipe().expect("pipe");
        drop(reader);
        let code = shim_command_to(&["version".into()], None, &mut writer).expect("closed pipe");
        assert_eq!(code, 0i32);
    }

    #[test]
    fn version_into_an_open_pipe_reaches_the_reader() {
        let (mut reader, mut writer) = io::pipe().expect("pipe");
        let code = shim_command_to(&["version".into()], None, &mut writer).expect("version");
        assert_eq!(code, 0i32);
        drop(writer);
        let mut text = String::new();
        let read = reader.read_to_string(&mut text).expect("read");
        assert_eq!(read, text.len());
        assert_eq!(text, format!("dx-shim {}\n", protocol::SHIM_VERSION));
    }
}
