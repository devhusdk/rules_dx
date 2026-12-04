//! Runs a sancov-instrumented test and writes its coverage as lcov.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs the test and the pinned llvm tools, which exit on their own"
)]

use dx_error::stdio;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use dx_error::stdio::eprint_line;

fn resolve(runfiles: &runfiles::Runfiles, var: &str) -> Result<PathBuf, String> {
    let key = env::var(var).map_err(|error| format!("{var}: {error}"))?;
    runfiles::rlocation!(runfiles, &key).ok_or_else(|| format!("cannot resolve {var}={key}"))
}

fn checked(command: &mut Command, what: &str) -> Result<Vec<u8>, String> {
    let out = command
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .output()
        .map_err(|error| format!("cannot run {what}: {error}"))?;
    if !out.status.success() {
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
    let input = scratch.join("addresses.txt");
    fs::write(&input, addresses).map_err(|error| format!("cannot write {}: {error}", input.display()))?;
    let stdin =
        fs::File::open(&input).map_err(|error| format!("cannot read {}: {error}", input.display()))?;
    let out = checked(
        Command::new(symbolizer).args(&args).stdin(stdin),
        "llvm-symbolizer",
    )?;
    String::from_utf8(out).map_err(|error| format!("llvm-symbolizer wrote non-UTF-8: {error}"))
}

fn run(args: &[OsString]) -> Result<u8, String> {
    let runfiles = runfiles::Runfiles::create().map_err(|error| format!("runfiles: {error}"))?;
    let test = resolve(&runfiles, "DX_SANCOV_UPSTREAM")?;
    let coverage_dir = env::var_os("COVERAGE_DIR").filter(|dir| !dir.is_empty());
    let scratch = env::var_os("TEST_TMPDIR")
        .map_or_else(env::temp_dir, PathBuf::from)
        .join("dx_sancov");
    fs::create_dir_all(&scratch)
        .map_err(|error| format!("cannot create {}: {error}", scratch.display()))?;
    let pcs_path = scratch.join("pcs.txt");
    let mut command = Command::new(&test);
    let configured = command.args(args).env_remove("DX_RUNTIME_TOOL");
    let status = if coverage_dir.is_some() {
        configured.env("DX_SANCOV_PCS", &pcs_path)
    } else {
        configured
    }
    .status()
        .map_err(|error| format!("cannot run {}: {error}", test.display()))?;
    let code = status
        .code()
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
    let lcov = dx_lcov::sancov_to_lcov(&pcs, &resolved_lines).map_err(|error| e.to_string())?;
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
    dx_atomic_fs::write_atomic(&report, kept.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", report.display()))?;
    Ok(code)
}

/// Runs the wrapped sancov test and writes its lcov report.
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
