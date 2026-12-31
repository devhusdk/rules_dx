use dx_host::Os;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

#[cfg(test)]
mod tests;

pub const USAGE: &str = "usage: dx capture [--stdout FILE] [--stderr FILE] [--status FILE] [--finding-exit CODE] [--expand-bazel] [--relativize] -- PROGRAM [ARG]...\n       dx capture --fail MESSAGE";

const ESCALATED: &str = ",-warnings-as-errors]";
const EXECUTION_ROOT: &str = "__BAZEL_EXECUTION_ROOT__";
const XCODE_PREFIX: &str = "__BAZEL_XCODE_";
const XCODE_DEVELOPER_DIR: &str = "__BAZEL_XCODE_DEVELOPER_DIR__";
const XCODE_SDKROOT: &str = "__BAZEL_XCODE_SDKROOT__";

#[derive(Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Request {
    pub command: Vec<String>,
    pub expand_bazel: bool,
    pub fail: Option<String>,
    pub finding_exit: Option<i32>,
    pub relativize: bool,
    pub status: Option<PathBuf>,
    pub stderr: Option<PathBuf>,
    pub stdout: Option<PathBuf>,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct Placeholders<'value> {
    pub developer_dir: Option<&'value str>,
    pub execution_root: &'value str,
    pub sdkroot: Option<&'value str>,
}

fn value(flag: &str, args: &mut impl Iterator<Item = String>) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{flag} needs a value"))
}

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
            "--finding-exit" => {
                let code = value(&arg, &mut args)?;
                request.finding_exit = Some(
                    code.parse()
                        .map_err(|_error| format!("{arg} needs an exit code, not {code}"))?,
                );
            }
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

#[must_use]
#[inline]
pub fn expand_execution_root(arg: &str, root: &str) -> String {
    arg.replace(EXECUTION_ROOT, root)
}

#[inline]
pub fn expand_bazel(args: &[String], values: &Placeholders<'_>) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(args.len());
    for original in args {
        let mut arg = expand_execution_root(original, values.execution_root);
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

fn root_prefixes(root: &str) -> Vec<Vec<u8>> {
    let bare = root.strip_prefix(r"\\?\").unwrap_or(root);
    let windows = bare.contains('\\') || dx_host::drive_prefix(bare);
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
    [verbatim, prefixes].concat()
}

#[must_use]
#[inline]
pub fn relativize(text: &[u8], root: &str) -> Vec<u8> {
    let prefixes = root_prefixes(root);
    let drive = dx_host::drive_prefix(root.strip_prefix(r"\\?\").unwrap_or(root));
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

fn program(name: &str, os: Os) -> String {
    match os {
        Os::Windows => name.replace('/', "\\"),
        _ => name.to_owned(),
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
    let (mut stderr_log, mut stdout_file, stderr_file) = match request.stderr.as_ref() {
        Some(path) => {
            let file = create(path)?;
            let log = clone(&file, path)?;
            let shared = (request.stdout.as_ref() == Some(path))
                .then(|| clone(&file, path))
                .transpose()?;
            (Some(log), shared, Some(file))
        }
        None => (None, None, None),
    };
    if let Some(path) = request
        .stdout
        .as_ref()
        .filter(|path| Some(*path) != request.stderr.as_ref())
    {
        stdout_file = Some(create(path)?);
    }
    let route = |file: Option<File>| file.map_or_else(Stdio::inherit, Stdio::from);
    let mut tool = Command::new(program(name, Os::host()));
    let _routed = tool
        .args(rest)
        .stdout(route(stdout_file))
        .stderr(route(stderr_file));
    match tool.spawn().and_then(|mut child| child.wait()) {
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

fn logs(request: &Request) -> Vec<&PathBuf> {
    let mut logs = Vec::new();
    for path in [request.stdout.as_ref(), request.stderr.as_ref()]
        .into_iter()
        .flatten()
    {
        if !logs.contains(&path) {
            logs.push(path);
        }
    }
    logs
}

fn is_located(line: &str) -> bool {
    let Some((place, _message)) = line.split_once(": ") else {
        return false;
    };
    let mut fields = place.rsplitn(3, ':');
    let mut numbered = || {
        fields
            .next()
            .is_some_and(|text| text.parse::<u32>().is_ok())
    };
    let position = numbered() && numbered();
    position && fields.next().is_some_and(|file| !file.is_empty())
}

fn is_finding(line: &str) -> bool {
    let text = line.trim_end();
    text.ends_with(ESCALATED) || (text.ends_with(']') && is_located(text))
}

fn finding_exit(request: &Request, code: i32) -> Result<i32, String> {
    let mut output = Vec::new();
    for path in logs(request) {
        output.extend(fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?);
    }
    if request.finding_exit == Some(code)
        && String::from_utf8_lossy(&output).lines().any(is_finding)
    {
        return Ok(0i32);
    }
    io::stderr()
        .write_all(&output)
        .map_err(|error| error.to_string())?;
    Ok(code)
}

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
        for path in logs(request) {
            relativize_file(path, values.execution_root)?;
        }
    }
    if let Some(path) = request.status.as_ref() {
        fs::write(path, format!("{code}\n"))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        return Ok(0i32);
    }
    if request.finding_exit.is_some() && code != 0i32 {
        return finding_exit(request, code);
    }
    Ok(code)
}

fn text(value: OsString) -> Result<String, String> {
    value
        .into_string()
        .map_err(|raw| format!("not UTF-8: {}", raw.to_string_lossy()))
}

fn execute(args: &[OsString]) -> Result<i32, String> {
    let words = args
        .iter()
        .cloned()
        .map(text)
        .collect::<Result<Vec<_>, _>>()?;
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

#[inline]
#[must_use]
pub fn run_process(args: &[OsString]) -> i32 {
    execute(args).unwrap_or_else(|error| {
        drop(writeln!(io::stderr(), "capture: {error}"));
        2i32
    })
}
