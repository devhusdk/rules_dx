//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::env;
use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::process::{Command, Stdio};

#[cfg(test)]
mod tests;

/// Usage.
pub const USAGE: &str = "usage: dx capture [--stdout FILE] [--stderr FILE] [--status FILE] [--ignore-exit] [--expand-bazel] -- PROGRAM [ARG]...\n       dx capture --fail MESSAGE";

const EXECUTION_ROOT: &str = "__BAZEL_EXECUTION_ROOT__";
const XCODE_PREFIX: &str = "__BAZEL_XCODE_";
const XCODE_DEVELOPER_DIR: &str = "__BAZEL_XCODE_DEVELOPER_DIR__";
const XCODE_SDKROOT: &str = "__BAZEL_XCODE_SDKROOT__";

/// Request.
#[derive(Debug, Default, PartialEq)]
pub struct Request {
    /// Stdout.
    pub stdout: Option<PathBuf>,
    /// Stderr.
    pub stderr: Option<PathBuf>,
    /// Status.
    pub status: Option<PathBuf>,
    /// Ignore exit.
    pub ignore_exit: bool,
    /// Expand bazel.
    pub expand_bazel: bool,
    /// Fail.
    pub fail: Option<String>,
    /// Command.
    pub command: Vec<String>,
}

/// Placeholders.
pub struct Placeholders<'a> {
    /// Execution root.
    pub execution_root: &'a str,
    /// Developer dir.
    pub developer_dir: Option<&'a str>,
    /// Sdkroot.
    pub sdkroot: Option<&'a str>,
}

fn value(flag: &str, args: &mut impl Iterator<Item = String>) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{flag} needs a value"))
}

/// Parse.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn parse(args: Vec<String>) -> Result<Request, String> {
    let mut request = Request::default();
    let mut args = args.into_iter();
    let mut separated = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--stdout" => request.stdout = Some(PathBuf::from(value(&arg, &mut args)?)),
            "--stderr" => request.stderr = Some(PathBuf::from(value(&arg, &mut args)?)),
            "--status" => request.status = Some(PathBuf::from(value(&arg, &mut args)?)),
            "--fail" => request.fail = Some(value(&arg, &mut args)?),
            "--ignore-exit" => request.ignore_exit = true,
            "--expand-bazel" => request.expand_bazel = true,
            "--" => {
                separated = true;
                break;
            }
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    request.command = args.collect();
    if request.fail.is_some() {
        if separated {
            return Err("--fail takes no program".to_owned());
        }
        return Ok(request);
    }
    if request.command.is_empty() {
        return Err("no program after --".to_owned());
    }
    Ok(request)
}

/// Expand bazel.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn expand_bazel(args: &[String], values: &Placeholders<'_>) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(args.len());
    for arg in args {
        let mut arg = arg.replace(EXECUTION_ROOT, values.execution_root);
        if arg.contains(XCODE_PREFIX) {
            let (Some(developer_dir), Some(sdkroot)) = (values.developer_dir, values.sdkroot)
            else {
                return Err(format!(
                    "cannot expand an Xcode placeholder in '{arg}': DEVELOPER_DIR and SDKROOT must both be set"
                ));
            };
            arg = arg
                .replace(XCODE_DEVELOPER_DIR, developer_dir)
                .replace(XCODE_SDKROOT, sdkroot);
        }
        out.push(arg);
    }
    Ok(out)
}

fn create(path: &Path) -> Result<File, String> {
    File::create(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn clone(file: &File, path: &Path) -> Result<File, String> {
    file.try_clone()
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn program(name: &str) -> String {
    if cfg!(windows) {
        name.replace('/', "\\")
    } else {
        name.to_owned()
    }
}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}

fn spawn(request: &Request, command: &[String]) -> Result<i32, String> {
    let Some((name, rest)) = command.split_first() else {
        return Err("no program after --".to_owned());
    };
    let mut child = Command::new(program(name));
    child.args(rest);
    let mut stderr_log = None;
    if let Some(path) = &request.stderr {
        let file = create(path)?;
        stderr_log = Some(clone(&file, path)?);
        if request.stdout.as_ref() == Some(path) {
            child.stdout(Stdio::from(clone(&file, path)?));
        }
        child.stderr(Stdio::from(file));
    }
    if let Some(path) = request
        .stdout
        .as_ref()
        .filter(|path| Some(*path) != request.stderr.as_ref())
    {
        child.stdout(Stdio::from(create(path)?));
    }
    match child.status() {
        Ok(status) => Ok(exit_code(status)),
        Err(error) => {
            use std::io::Write as _;
            let message = format!("capture: {name}: {error}\n");
            match stderr_log.as_mut() {
                Some(log) => log
                    .write_all(message.as_bytes())
                    .map_err(|error| error.to_string())?,
                None => eprint!("{message}"),
            }
            Ok(127)
        }
    }
}

/// Run.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run(request: &Request, values: &Placeholders<'_>) -> Result<i32, String> {
    if let Some(message) = &request.fail {
        eprintln!("{message}");
        return Ok(1);
    }
    let command = if request.expand_bazel {
        expand_bazel(&request.command, values)?
    } else {
        request.command.clone()
    };
    let code = spawn(request, &command)?;
    if let Some(path) = &request.status {
        fs::write(path, format!("{code}\n"))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        return Ok(0);
    }
    Ok(if request.ignore_exit { 0 } else { code })
}

fn text(value: OsString) -> Result<String, String> {
    value
        .into_string()
        .map_err(|raw| format!("not UTF-8: {}", raw.to_string_lossy()))
}

fn execute(args: impl IntoIterator<Item = OsString>) -> Result<i32, String> {
    let args = args.into_iter().map(text).collect::<Result<Vec<_>, _>>()?;
    let request = parse(args).map_err(|error| format!("{error}\n{USAGE}"))?;
    let cwd = env::current_dir().map_err(|error| error.to_string())?;
    let cwd = text(cwd.into_os_string())?;
    let developer_dir = env::var("DEVELOPER_DIR").ok().filter(|v| !v.is_empty());
    let sdkroot = env::var("SDKROOT").ok().filter(|v| !v.is_empty());
    run(
        &request,
        &Placeholders {
            execution_root: &cwd,
            developer_dir: developer_dir.as_deref(),
            sdkroot: sdkroot.as_deref(),
        },
    )
}

/// Run process.
#[inline]
pub fn run_process(args: impl IntoIterator<Item = OsString>) -> i32 {
    execute(args).unwrap_or_else(|error| {
        eprintln!("capture: {error}");
        2_i32
    })
}
