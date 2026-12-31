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
const USER_INCLUDES: &str = "DX_NVCC_USER_INCLUDES";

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

struct SearchDirs {
    system: Vec<Vec<u8>>,
    user: Vec<Vec<u8>>,
}

struct File {
    dir: Vec<u8>,
    path: Vec<u8>,
    system: bool,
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

fn backslashed(path: &[u8]) -> Vec<u8> {
    path.iter()
        .map(|byte| if *byte == b'/' { b'\\' } else { *byte })
        .collect()
}

fn before_last(path: &[u8], separators: &[u8]) -> Option<Vec<u8>> {
    let end = path.iter().rposition(|byte| separators.contains(byte))?;
    path.get(..end).map(backslashed)
}

// Why: cl.exe joins the directory that found a header and the name in the source with a backslash and keeps the slashes of that name. A directory that can also have found it for user code decides for user code, so that no warning is lost.
fn is_system(path: &[u8], open: &[File], dirs: &SearchDirs) -> bool {
    let Some(found_in) = before_last(path, b"\\") else {
        return false;
    };
    let beside_user = open.iter().any(|file| !file.system && file.dir == found_in);
    if beside_user || dirs.user.contains(&found_in) {
        return false;
    }
    dirs.system.contains(&found_in) || open.last().is_some_and(|file| file.dir == found_in)
}

fn enter(path: Vec<u8>, open: &mut Vec<File>, dirs: &SearchDirs) -> bool {
    if let Some(index) = open.iter().rposition(|file| file.path == path) {
        open.truncate(index.saturating_add(1));
    } else {
        let system = !open.is_empty() && is_system(&path, open, dirs);
        open.push(File {
            dir: before_last(&path, b"/\\").unwrap_or_default(),
            path,
            system,
        });
    }
    open.last().is_some_and(|file| file.system)
}

// Why: a raw string in user code can hold a line that looks like a directive, so only the lines that need the flag change
fn mark_system_headers(text: &[u8], dirs: &SearchDirs) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut open = Vec::new();
    for line in text.split_inclusive(|byte| *byte == b'\n') {
        let system = line_path(line).is_some_and(|path| enter(path, &mut open, dirs));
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
fn both_spellings(dirs: impl Iterator<Item = PathBuf>, cwd: &Path) -> Result<OsString, String> {
    let spellings = dirs
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| [cwd.join(&dir).components().collect(), dir]);
    env::join_paths(spellings).map_err(|error| error.to_string())
}

fn flag_dirs(args: &[OsString], flag: &str) -> impl Iterator<Item = PathBuf> {
    args.iter().enumerate().filter_map(move |(index, arg)| {
        let joined = arg.to_str()?.strip_prefix(flag)?;
        if joined.is_empty() {
            args.get(index.saturating_add(1)).map(PathBuf::from)
        } else {
            Some(PathBuf::from(joined))
        }
    })
}

fn front_end_env(
    args: &[OsString],
    nvcc: &Path,
    cicc_path: &Path,
    host: &Host<'_>,
) -> Result<Vec<(&'static str, OsString)>, String> {
    let toolchain = host.include.iter().flat_map(env::split_paths);
    let system = both_spellings(toolchain.chain(flag_dirs(args, "-isystem")), host.cwd)?;
    let user = both_spellings(flag_dirs(args, "-I"), host.cwd)?;
    let real = |dir: &Path, name: &str| {
        let path = host.cwd.join(dir).join(format!("{name}{EXE_SUFFIX}"));
        path.components().collect::<PathBuf>().into_os_string()
    };
    let bin = nvcc.parent().unwrap_or_else(|| Path::new(""));
    Ok(vec![
        (CICC_PATH, host.own_dir.as_os_str().to_owned()),
        (CICC, real(cicc_path, "cicc")),
        (CUDAFE, real(bin, "cudafe++")),
        (SYSTEM_INCLUDES, system),
        (USER_INCLUDES, user),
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

fn passed_dirs(dirs: &OsStr) -> Vec<Vec<u8>> {
    env::split_paths(dirs)
        .map(|dir| backslashed(dir.as_os_str().as_encoded_bytes()))
        .collect()
}

fn front_end(variable: &str, args: Vec<OsString>) -> Result<Plan, String> {
    let program = env::var_os(variable).ok_or_else(|| format!("{variable} is not set"))?;
    let dirs = SearchDirs {
        system: passed_dirs(&env::var_os(SYSTEM_INCLUDES).unwrap_or_default()),
        user: passed_dirs(&env::var_os(USER_INCLUDES).unwrap_or_default()),
    };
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
