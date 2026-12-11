use dx_error::stdio;
use dx_process_core::lifecycle::run_command_streamed;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const USAGE: &str =
    "usage: hpc_coverage <test> <hpc_lcov> [<mix file>...] -- [<test argument>...]";
const EXIT_USAGE: i32 = 2;

pub(crate) type Failure = (i32, String);

fn usage() -> Failure {
    (EXIT_USAGE, USAGE.to_owned())
}

pub(crate) fn hpc_dir(mix: &Path) -> PathBuf {
    let parent = mix.parent().unwrap_or(mix);
    let mut ancestors: Vec<&Path> = parent.ancestors().collect();
    ancestors.reverse();
    ancestors
        .into_iter()
        .find(|dir| {
            dir.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with("_.hpc"))
        })
        .unwrap_or(parent)
        .to_path_buf()
}

pub(crate) fn hpc_dirs(mix: &[OsString]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = mix.iter().map(|file| hpc_dir(Path::new(file))).collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

pub(crate) fn tix_path(outputs: &Path, test: &Path) -> PathBuf {
    let stem = test
        .file_stem()
        .map_or_else(|| "test".into(), OsStr::to_os_string);
    let mut name = stem;
    name.push(".tix");
    outputs.join(name)
}

pub(crate) fn lcov_args(coverage: &Path, tix: &Path, dirs: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![
        coverage.join("haskell.dat").into_os_string(),
        tix.as_os_str().to_os_string(),
    ];
    args.extend(dirs.iter().map(|dir| dir.clone().into_os_string()));
    args
}

fn status(
    program: &OsString,
    args: &[OsString],
    env: &[(&str, &OsString)],
) -> Result<i32, Failure> {
    run_command_streamed(Command::new(program).args(args).envs(env.iter().copied()))
        .map(|exit| exit.code().unwrap_or(1i32))
        .map_err(|error| {
            let program = Path::new(program).display();
            (1i32, format!("cannot run {program}: {error}"))
        })
}

pub(crate) fn run(
    args: &[OsString],
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<i32, Failure> {
    let (Some(test), Some(lcov), Some(rest)) = (args.first(), args.get(1), args.get(2..)) else {
        return Err(usage());
    };
    let split = rest.iter().position(|arg| arg == "--").ok_or_else(usage)?;
    let (mix, tail) = rest.split_at(split);
    let test_args = tail.get(1..).unwrap_or_default();
    let set = |name: &str| env(name).filter(|value| !value.is_empty());
    let Some(coverage) = set("COVERAGE_DIR") else {
        return status(test, test_args, &[]);
    };
    let outputs = set("TEST_UNDECLARED_OUTPUTS_DIR")
        .ok_or_else(|| (1i32, "TEST_UNDECLARED_OUTPUTS_DIR is not set".to_owned()))?;
    let tix = tix_path(Path::new(&outputs), Path::new(test)).into_os_string();
    let code = status(test, test_args, &[("HPCTIXFILE", &tix)])?;
    if code != 0i32 {
        return Ok(code);
    }
    if !Path::new(&tix).is_file() {
        stdio::eprint_line(format_args!("dx: the Haskell test wrote no .tix file"));
        return Ok(1);
    }
    status(
        lcov,
        &lcov_args(Path::new(&coverage), Path::new(&tix), &hpc_dirs(mix)),
        &[],
    )
}
