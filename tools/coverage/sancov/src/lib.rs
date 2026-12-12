use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use dx_error::stdio::eprint_line;
use dx_process_core::capture::run_captured_with_input;
use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};

const TOOL_TIMEOUT: Duration = Duration::from_mins(10);

fn open_runfiles() -> io::Result<dx_path::Resolver> {
    let resolved = dx_path::Resolver::for_environment();
    if env::var_os("RUNFILES_MANIFEST_FILE").is_some_and(|value| !value.is_empty()) {
        return resolved;
    }
    resolved.or_else(|error| {
        env::current_exe()
            .and_then(|exe| dx_path::Resolver::for_executable(&exe))
            .map_err(|_unlocated| error)
    })
}

fn resolve(resolver: &dx_path::Resolver, var: &str) -> Result<PathBuf, String> {
    let key = env::var(var).map_err(|error| format!("{var}: {error}"))?;
    resolver
        .lookup(&key)
        .map_err(|error| format!("cannot resolve {var}={key}: {error}"))
}

fn checked(command: &mut Command, input: Option<&[u8]>, what: &str) -> Result<Vec<u8>, String> {
    let out = run_captured_with_input(command, input, TOOL_TIMEOUT)
        .map_err(|error| format!("cannot run {what}: {error}"))?;
    if !out.success() {
        return Err(format!(
            "{what} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(out.stdout)
}

fn symbolize(
    symbolizer: &Path,
    dsymutil: Option<&Path>,
    test: &Path,
    pcs: &str,
    scratch: &Path,
) -> Result<String, String> {
    let mut args: Vec<OsString> = vec!["--obj".into(), test.into(), "--addresses".into()];
    if let Some(tool) = dsymutil {
        let dsym = scratch.join("test.dSYM");
        let _log = checked(
            Command::new(tool).arg(test).arg("-o").arg(&dsym),
            None,
            "dsymutil",
        )?;
        let mut hint = OsString::from("--dsym-hint=");
        hint.push(&dsym);
        args.push(hint);
    }
    let mut addresses = String::new();
    for address in pcs
        .lines()
        .filter_map(|line| line.split_whitespace().next())
    {
        addresses.push_str(address);
        addresses.push('\n');
    }
    let out = checked(
        Command::new(symbolizer).args(&args),
        Some(addresses.as_bytes()),
        "llvm-symbolizer",
    )?;
    String::from_utf8(out).map_err(|error| format!("llvm-symbolizer wrote non-UTF-8: {error}"))
}

fn run(args: &[OsString]) -> Result<u8, String> {
    let runfiles = open_runfiles().map_err(|error| format!("runfiles: {error}"))?;
    let test = resolve(&runfiles, "DX_SANCOV_UPSTREAM")?;
    let coverage_dir = env::var_os("COVERAGE_DIR").filter(|dir| !dir.is_empty());
    let scratch = env::var_os("TEST_TMPDIR")
        .map_or_else(env::temp_dir, PathBuf::from)
        .join("dx_sancov");
    fs::create_dir_all(&scratch)
        .map_err(|error| format!("cannot create {}: {error}", scratch.display()))?;
    let pcs_path = scratch.join("pcs.txt");
    let mut vars: Vec<(OsString, OsString)> = env::vars_os()
        .filter(|(key, _)| key != "DX_RUNTIME_TOOL")
        .collect();
    if coverage_dir.is_some() {
        vars.push(("DX_SANCOV_PCS".into(), pcs_path.clone().into_os_string()));
    }
    let cwd = env::current_dir().map_err(|error| format!("no working directory: {error}"))?;
    let spec = StreamSpec::new(
        iter::once(test.clone().into_os_string())
            .chain(args.iter().cloned())
            .collect(),
        cwd,
        EnvPolicy::Controlled { vars },
        lifecycle::stream_group(),
    );
    let outcome = lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None)
        .map_err(|error| format!("cannot run {}: {error}", test.display()))?;
    let code = if let StreamOutcome::Exited(exit) = outcome {
        exit.code()
    } else {
        None
    }
    .and_then(|code| u8::try_from(code).ok())
    .unwrap_or(1);
    let Some(report_dir) = coverage_dir else {
        return Ok(code);
    };
    let pcs = fs::read_to_string(&pcs_path)
        .map_err(|error| format!("{} wrote no sancov PCs: {error}", test.display()))?;
    if pcs.trim().is_empty() {
        return Err(format!("{} wrote no sancov PCs", test.display()));
    }
    let symbolizer = resolve(&runfiles, "DX_LLVM_SYMBOLIZER")?;
    let dsymutil = match env::var_os("DX_DSYMUTIL") {
        Some(_) => Some(resolve(&runfiles, "DX_DSYMUTIL")?),
        None => None,
    };
    let resolved_lines = symbolize(&symbolizer, dsymutil.as_deref(), &test, &pcs, &scratch)?;
    let lcov = dx_lcov::sancov_to_lcov(&pcs, &resolved_lines).map_err(|error| error.to_string())?;
    let sources_path = resolve(&runfiles, "DX_SANCOV_SOURCES")?;
    let list = fs::read_to_string(&sources_path)
        .map_err(|error| format!("cannot read {}: {error}", sources_path.display()))?;
    let sources: Vec<&str> = list.lines().filter(|line| !line.is_empty()).collect();
    let kept = dx_lcov::keep_sources(&lcov, &sources);
    if kept.is_empty() && !sources.is_empty() {
        eprint_line(format_args!(
            "dx: no sancov line maps to a listed source of {}",
            test.display()
        ));
    }
    let report = Path::new(&report_dir).join("sancov.dat");
    dx_atomic_fs::write_scratch(&report, kept.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", report.display()))?;
    Ok(code)
}

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprint_line(format_args!("dx: {error}"));
            ExitCode::FAILURE
        }
    }
}
