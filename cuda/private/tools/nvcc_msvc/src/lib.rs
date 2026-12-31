use std::env;
use std::env::consts::EXE_SUFFIX;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(test)]
mod lib_tests;

const CICC_PATH: &str = "CICC_PATH";
const CICC: &str = "DX_NVCC_CICC";
const CUDAFE: &str = "DX_NVCC_CUDAFE";
const SYSTEM_INCLUDES: &str = "DX_NVCC_SYSTEM_INCLUDES";

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    args: Vec<OsString>,
    env: Vec<(&'static str, OsString)>,
    program: PathBuf,
}

struct Host<'host> {
    cicc_path: Option<OsString>,
    cwd: &'host Path,
    include: Option<OsString>,
    own_dir: &'host Path,
}

fn unescaped(path: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(path.len());
    let mut escaped = false;
    for &byte in path {
        escaped = byte == b'\\' && !escaped;
        if !escaped {
            out.push(byte);
        }
    }
    out
}

fn line_path(line: &[u8]) -> Option<Vec<u8>> {
    let directive = line.trim_ascii().strip_prefix(b"#line ")?;
    let quote = directive.iter().position(|byte| *byte == b'"')?;
    let path = directive.get(quote..)?;
    Some(unescaped(path.strip_prefix(b"\"")?.strip_suffix(b"\"")?))
}

fn parent(path: &[u8]) -> &[u8] {
    let separator = path.iter().rposition(|byte| matches!(byte, b'/' | b'\\'));
    separator
        .and_then(|end| path.get(..end))
        .unwrap_or_default()
}

fn depth(path: &[u8], dir: &[u8]) -> Option<usize> {
    path.strip_prefix(dir)?
        .starts_with(b"\\")
        .then_some(dir.len())
}

// Why: a package on -isystem can also hold the source, whose directory cl.exe spells the same, so the deepest directory decides and the one of the source wins a tie
fn is_system(path: &[u8], source: &[u8], system_dirs: &[PathBuf]) -> bool {
    let system = system_dirs
        .iter()
        .filter_map(|dir| depth(path, dir.as_os_str().as_encoded_bytes()))
        .max();
    system > depth(path, parent(source))
}

// Why: a raw string in user code can hold a line that looks like a directive, so only the lines that need the flag change
fn mark_system_headers(text: &[u8], system_dirs: &[PathBuf]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut source = None;
    for line in text.split_inclusive(|byte| *byte == b'\n') {
        let system = line_path(line).is_some_and(|path| {
            let source = source.get_or_insert_with(|| path.clone());
            is_system(&path, source, system_dirs)
        });
        if !system {
            out.extend_from_slice(line);
            continue;
        }
        let directive = line.trim_ascii();
        out.extend_from_slice(b"# ");
        out.extend_from_slice(directive.strip_prefix(b"#line ").unwrap_or(directive));
        out.extend_from_slice(b" 3");
        out.extend(line.iter().skip(line.trim_ascii_end().len()));
    }
    out
}

// Why: cl.exe writes the path of a header as the include directory it was given or, under flags such as /pathmap, as the absolute one
fn system_dirs(args: &[OsString], include: Option<&OsStr>, cwd: &Path) -> Vec<PathBuf> {
    let toolchain = include.into_iter().flat_map(env::split_paths);
    let flags = args.iter().zip(args.iter().skip(1));
    let isystem = flags
        .filter(|(flag, _)| *flag == "-isystem")
        .map(|(_, dir)| PathBuf::from(dir));
    toolchain
        .chain(isystem)
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| [cwd.join(&dir).components().collect(), dir])
        .collect()
}

fn front_end_env(
    args: &[OsString],
    nvcc: &Path,
    cicc_path: &Path,
    host: &Host<'_>,
) -> Result<Vec<(&'static str, OsString)>, String> {
    let dirs = system_dirs(args, host.include.as_deref(), host.cwd);
    let system_includes = env::join_paths(dirs).map_err(|error| error.to_string())?;
    let real = |dir: &Path, name: &str| {
        let path = host.cwd.join(dir).join(format!("{name}{EXE_SUFFIX}"));
        path.components().collect::<PathBuf>().into_os_string()
    };
    let bin = nvcc.parent().unwrap_or_else(|| Path::new(""));
    Ok(vec![
        (CICC_PATH, host.own_dir.as_os_str().to_owned()),
        (CICC, real(cicc_path, "cicc")),
        (CUDAFE, real(bin, "cudafe++")),
        (SYSTEM_INCLUDES, system_includes),
    ])
}

fn launch(args: Vec<OsString>, host: &Host<'_>) -> Result<Plan, String> {
    let root = host
        .cwd
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8", host.cwd.display()))?;
    let mut args = args.into_iter();
    let (Some(separator), Some(nvcc)) = (args.next(), args.next()) else {
        return Err("usage: dx-nvcc -- NVCC [ARG]...".to_owned());
    };
    if separator != "--" {
        return Err(format!("expected --, not {}", separator.display()));
    }
    let args = args
        .map(|arg| match arg.to_str() {
            Some(text) => OsString::from(capture::expand_execution_root(text, root)),
            None => arg,
        })
        .collect::<Vec<_>>();
    let program: PathBuf = Path::new(&nvcc).components().collect();
    let env = match host.cicc_path.as_ref() {
        Some(cicc_path) => front_end_env(&args, &program, Path::new(cicc_path), host)?,
        None => Vec::new(),
    };
    Ok(Plan { args, env, program })
}

fn front_end(variable: &str, args: Vec<OsString>) -> Result<Plan, String> {
    let program = env::var_os(variable).ok_or_else(|| format!("{variable} is not set"))?;
    let system_includes = env::var_os(SYSTEM_INCLUDES).unwrap_or_default();
    let dirs: Vec<PathBuf> = env::split_paths(&system_includes).collect();
    for path in args.iter().map(Path::new) {
        if path.extension().is_some_and(|extension| extension == "ii") {
            let failed = |error| format!("{}: {error}", path.display());
            let text = fs::read(path).map_err(failed)?;
            fs::write(path, mark_system_headers(&text, &dirs)).map_err(failed)?;
        }
    }
    Ok(Plan {
        args,
        env: Vec::new(),
        program: PathBuf::from(program),
    })
}

fn plan(argv0: &OsStr, args: Vec<OsString>) -> Result<Plan, String> {
    match Path::new(argv0).file_stem().and_then(OsStr::to_str) {
        Some("cicc") => front_end(CICC, args),
        Some("cudafe++") => front_end(CUDAFE, args),
        _ => {
            let cwd = env::current_dir().map_err(|error| error.to_string())?;
            let own = env::current_exe().map_err(|error| error.to_string())?;
            let own_dir = own
                .parent()
                .ok_or_else(|| format!("{} has no directory", own.display()))?;
            launch(
                args,
                &Host {
                    cicc_path: env::var_os(CICC_PATH),
                    cwd: &cwd,
                    include: env::var_os("INCLUDE"),
                    own_dir,
                },
            )
        }
    }
}

fn execute(argv0: &OsStr, args: Vec<OsString>) -> Result<i32, String> {
    let plan = plan(argv0, args)?;
    let status = Command::new(&plan.program)
        .args(&plan.args)
        .envs(plan.env)
        .status()
        .map_err(|error| format!("{}: {error}", plan.program.display()))?;
    Ok(status.code().unwrap_or(1))
}

#[must_use]
#[inline]
pub fn run_tool(argv0: &OsStr, args: Vec<OsString>) -> i32 {
    execute(argv0, args).unwrap_or_else(|error| {
        eprintln!("nvcc_msvc: {error}");
        1
    })
}
