//! Runs a program with its output captured to files, for the `capture` subcommand.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

#[cfg(test)]
mod tests;

/// Usage text printed with every argument error.
pub const USAGE: &str = "usage: dx capture [--stdout FILE] [--stderr FILE] [--status FILE] [--ignore-exit] [--expand-bazel] [--relativize] -- PROGRAM [ARG]...\n       dx capture --fail MESSAGE";

const EXECUTION_ROOT: &str = "__BAZEL_EXECUTION_ROOT__";
const XCODE_PREFIX: &str = "__BAZEL_XCODE_";
const XCODE_DEVELOPER_DIR: &str = "__BAZEL_XCODE_DEVELOPER_DIR__";
const XCODE_SDKROOT: &str = "__BAZEL_XCODE_SDKROOT__";

/// A parsed `dx capture` command line.
#[derive(Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Request {
    /// Program and arguments to run.
    pub command: Vec<String>,
    /// Expand Bazel execution-root and Xcode placeholders in the arguments.
    pub expand_bazel: bool,
    /// Print this message and fail instead of running a program.
    pub fail: Option<String>,
    /// Exit zero whatever the program exits with.
    pub ignore_exit: bool,
    /// Strip the working-directory prefix from the captured output, so it does not depend on where the action ran.
    pub relativize: bool,
    /// File that receives the exit code instead of the process exit.
    pub status: Option<PathBuf>,
    /// File that receives the program's standard error.
    pub stderr: Option<PathBuf>,
    /// File that receives the program's standard output.
    pub stdout: Option<PathBuf>,
}

/// Values substituted for Bazel placeholders.
#[derive(Debug)]
#[non_exhaustive]
pub struct Placeholders<'value> {
    /// Replaces the Xcode developer directory placeholder.
    pub developer_dir: Option<&'value str>,
    /// Replaces the execution-root placeholder.
    pub execution_root: &'value str,
    /// Replaces the Xcode SDK root placeholder.
    pub sdkroot: Option<&'value str>,
}

fn value(flag: &str, args: &mut impl Iterator<Item = String>) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{flag} needs a value"))
}

/// Parses the arguments that follow the `capture` subcommand.
///
/// # Errors
///
/// Returns a message when an option is unknown or missing its value, or when
/// the program is missing or unexpected.
#[inline]
pub fn parse(arguments: Vec<String>) -> Result<Request, String> {
    let mut request = Request::default();
    let mut args = arguments.into_iter();
    let mut separated = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--stdout" => request.stdout = Some(PathBuf::from(value(&arg, &mut args)?)),
            "--stderr" => request.stderr = Some(PathBuf::from(value(&arg, &mut args)?)),
            "--status" => request.status = Some(PathBuf::from(value(&arg, &mut args)?)),
            "--fail" => request.fail = Some(value(&arg, &mut args)?),
            "--ignore-exit" => request.ignore_exit = true,
            "--expand-bazel" => request.expand_bazel = true,
            "--relativize" => request.relativize = true,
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

/// Replaces the Bazel placeholders in `args`.
///
/// # Errors
///
/// Returns a message when an Xcode placeholder appears without both
/// `DEVELOPER_DIR` and `SDKROOT`.
#[inline]
pub fn expand_bazel(args: &[String], values: &Placeholders<'_>) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(args.len());
    for original in args {
        let mut arg = original.replace(EXECUTION_ROOT, values.execution_root);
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

/// Spellings of `root` followed by a separator that a tool may print, on any host.
fn root_prefixes(root: &str) -> Vec<Vec<u8>> {
    let bare = root.strip_prefix(r"\\?\").unwrap_or(root);
    let windows = bare.contains('\\')
        || matches!(bare.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    let mut spellings = vec![bare.replace('\\', "/")];
    if windows {
        spellings.push(bare.replace('/', "\\"));
    }
    let mut prefixes = Vec::new();
    for spelling in spellings {
        let trimmed = spelling.trim_end_matches(['/', '\\']);
        if trimmed.is_empty() {
            continue;
        }
        for separator in ["/", "\\"] {
            let prefix = format!("{trimmed}{separator}").into_bytes();
            if !prefixes.contains(&prefix) {
                prefixes.push(prefix);
            }
        }
    }
    let verbatim = prefixes
        .iter()
        .map(|prefix| [br"\\?\".as_slice(), prefix].concat())
        .collect::<Vec<_>>();
    // A verbatim spelling goes first so it wins over the plain one it contains.
    [verbatim, prefixes].concat()
}

/// Removes every `root` plus separator from `text`; a drive-letter root matches in any letter case.
#[must_use]
#[inline]
pub fn relativize(text: &[u8], root: &str) -> Vec<u8> {
    let prefixes = root_prefixes(root);
    let drive = matches!(root.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    let windows = drive || root.contains('\\');
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    let mut in_path = false;
    while let Some((first, tail)) = rest.split_first() {
        let hit = prefixes.iter().find(|prefix| {
            rest.get(..prefix.len()).is_some_and(|head| {
                if drive {
                    head.eq_ignore_ascii_case(prefix)
                } else {
                    head == prefix.as_slice()
                }
            })
        });
        if let Some(prefix) = hit {
            rest = rest.get(prefix.len()..).unwrap_or_default();
            in_path = windows;
        } else {
            // The remainder of a stripped Windows path is written with `/`, as the parsers expect.
            in_path = in_path && !b" \t\r\n:()[]<>\"',".contains(first);
            out.push(if in_path && *first == b'\\' {
                b'/'
            } else {
                *first
            });
            rest = tail;
        }
    }
    out
}

fn relativize_file(path: &Path, root: &str) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    fs::write(path, relativize(&bytes, root))
        .map_err(|error| format!("{}: {error}", path.display()))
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
            return 128i32.saturating_add(signal);
        }
    }
    1i32
}

fn spawn(request: &Request, command: &[String]) -> Result<i32, String> {
    let Some((name, rest)) = command.split_first() else {
        return Err("no program after --".to_owned());
    };
    let (mut stderr_log, mut stdout_stdio, stderr_stdio) = match request.stderr.as_ref() {
        Some(path) => {
            let file = create(path)?;
            let log = clone(&file, path)?;
            let shared = (request.stdout.as_ref() == Some(path))
                .then(|| clone(&file, path))
                .transpose()?
                .map(Stdio::from);
            (Some(log), shared, Some(Stdio::from(file)))
        }
        None => (None, None, None),
    };
    if let Some(path) = request
        .stdout
        .as_ref()
        .filter(|path| Some(*path) != request.stderr.as_ref())
    {
        stdout_stdio = Some(Stdio::from(create(path)?));
    }
    let outcome = Command::new(program(name))
        .args(rest)
        .stdout(stdout_stdio.unwrap_or_else(Stdio::inherit))
        .stderr(stderr_stdio.unwrap_or_else(Stdio::inherit))
        .status();
    match outcome {
        Ok(status) => Ok(exit_code(status)),
        Err(spawn_error) => {
            let message = format!("capture: {name}: {spawn_error}\n");
            match stderr_log.as_mut() {
                Some(log) => log
                    .write_all(message.as_bytes())
                    .map_err(|write_error| write_error.to_string())?,
                None => drop(write!(io::stderr(), "{message}")),
            }
            Ok(127i32)
        }
    }
}

/// Runs the request and returns the exit code the process should use.
///
/// # Errors
///
/// Returns a message when an output file cannot be written or a placeholder
/// cannot be expanded.
#[inline]
pub fn run(request: &Request, values: &Placeholders<'_>) -> Result<i32, String> {
    if let Some(message) = request.fail.as_ref() {
        drop(writeln!(io::stderr(), "{message}"));
        return Ok(1i32);
    }
    let command = if request.expand_bazel {
        expand_bazel(&request.command, values)?
    } else {
        request.command.clone()
    };
    let code = spawn(request, &command)?;
    if request.relativize {
        let mut logs = Vec::new();
        for path in [request.stdout.as_ref(), request.stderr.as_ref()]
            .into_iter()
            .flatten()
        {
            if !logs.contains(&path) {
                logs.push(path);
            }
        }
        for path in logs {
            relativize_file(path, values.execution_root)?;
        }
    }
    if let Some(path) = request.status.as_ref() {
        fs::write(path, format!("{code}\n"))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        return Ok(0i32);
    }
    Ok(if request.ignore_exit { 0i32 } else { code })
}

fn text(value: OsString) -> Result<String, String> {
    value
        .into_string()
        .map_err(|raw| format!("not UTF-8: {}", raw.to_string_lossy()))
}

fn execute<I>(args: I) -> Result<i32, String>
where
    I: IntoIterator<Item = OsString>,
{
    let words = args.into_iter().map(text).collect::<Result<Vec<_>, _>>()?;
    let request = parse(words).map_err(|error| format!("{error}\n{USAGE}"))?;
    let current = env::current_dir().map_err(|error| error.to_string())?;
    let cwd = text(current.into_os_string())?;
    let developer_dir = env::var("DEVELOPER_DIR")
        .ok()
        .filter(|text| !text.is_empty());
    let sdkroot = env::var("SDKROOT").ok().filter(|text| !text.is_empty());
    run(
        &request,
        &Placeholders {
            execution_root: &cwd,
            developer_dir: developer_dir.as_deref(),
            sdkroot: sdkroot.as_deref(),
        },
    )
}

/// Runs the subcommand with the arguments after `capture` and returns its exit code.
#[inline]
#[must_use]
pub fn run_process<I>(args: I) -> i32
where
    I: IntoIterator<Item = OsString>,
{
    execute(args).unwrap_or_else(|error| {
        drop(writeln!(io::stderr(), "capture: {error}"));
        2i32
    })
}
