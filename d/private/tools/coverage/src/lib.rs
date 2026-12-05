#![deny(clippy::indexing_slicing, clippy::string_slice)]
//! Runs a D test binary and converts its `.lst` coverage into lcov.
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

mod lst;

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{self, Command, ExitCode};

fn runfiles_root() -> Option<PathBuf> {
    env::var_os("RUNFILES_DIR")
        .or_else(|| env::var_os("TEST_SRCDIR"))
        .map(PathBuf::from)
}

fn manifest_lookup(rlocation: &str) -> Option<PathBuf> {
    let manifest = env::var_os("RUNFILES_MANIFEST_FILE")?;
    let text = fs::read_to_string(manifest).ok()?;
    text.lines().find_map(|line| {
        let (key, target) = line.split_once(' ')?;
        (key == rlocation).then(|| PathBuf::from(target))
    })
}

fn resolve(rlocation: &str) -> Result<PathBuf, String> {
    if let Some(path) = runfiles_root()
        .map(|root| root.join(rlocation))
        .filter(|path| path.exists())
    {
        return Ok(path);
    }
    manifest_lookup(rlocation).ok_or_else(|| format!("{rlocation} is not in the runfiles"))
}

fn lcov_of(dir: &Path) -> String {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|items| {
            items
                .filter_map(|entry| entry.ok().map(|found| found.path()))
                .filter(|path| path.extension().is_some_and(|ext| ext == "lst"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
        .iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .filter_map(|text| lst::lst_to_lcov(&text))
        .collect()
}

fn run() -> Result<i32, String> {
    let upstream_name = env::var("DX_D_COVERAGE_UPSTREAM")
        .map_err(|err| format!("DX_D_COVERAGE_UPSTREAM is not set: {err}"))?;
    let upstream = resolve(&upstream_name)?;
    let mut args: Vec<String> = env::args().skip(1).collect();
    let coverage_dir = env::var_os("COVERAGE_DIR").map(PathBuf::from);
    let lst_dir = env::var_os("TEST_TMPDIR")
        .map_or_else(env::temp_dir, PathBuf::from)
        .join("dx_d_lst");
    if coverage_dir.is_some() {
        fs::create_dir_all(&lst_dir)
            .map_err(|err| format!("cannot create {}: {err}", lst_dir.display()))?;
        args.push(format!(
            "--DRT-covopt=dstpath:{} merge:0",
            lst_dir.display()
        ));
    }
    let status = Command::new(&upstream)
        .args(&args)
        .status()
        .map_err(|err| format!("cannot run {}: {err}", upstream.display()))?;
    if let Some(dir) = coverage_dir {
        let dat = dir.join("d.dat");
        fs::write(&dat, lcov_of(&lst_dir))
            .map_err(|err| format!("cannot write {}: {err}", dat.display()))?;
    }
    Ok(status.code().unwrap_or(1))
}

/// Runs the launcher and exits with the D binary's status.
#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let code = run().unwrap_or_else(|message| {
        drop(writeln!(io::stderr(), "dx: {message}"));
        1i32
    });
    process::exit(code);
}
