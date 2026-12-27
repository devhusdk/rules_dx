mod lst;

use dx_path_resolve::Resolver;
use dx_process_core::lifecycle::run_command_streamed;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{self, Command, ExitCode};

fn lcov_of(dir: &Path) -> Result<String, String> {
    let failed = |path: &Path, err: io::Error| format!("cannot read {}: {err}", path.display());
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(|err| failed(dir, err))? {
        let path = entry.map_err(|err| failed(dir, err))?.path();
        if path.extension().is_some_and(|ext| ext == "lst") {
            files.push(path);
        }
    }
    files.sort();
    let mut report = String::new();
    for path in files {
        let text = fs::read_to_string(&path).map_err(|err| failed(&path, err))?;
        report.extend(lst::lst_to_lcov(&text));
    }
    Ok(report)
}

fn run() -> Result<i32, String> {
    let upstream_name = env::var("DX_D_COVERAGE_UPSTREAM")
        .map_err(|err| format!("DX_D_COVERAGE_UPSTREAM is not set: {err}"))?;
    let upstream = Resolver::for_environment()
        .and_then(|runfiles| runfiles.lookup(&upstream_name))
        .map_err(|err| format!("{upstream_name}: {err}"))?;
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
    let exit = run_command_streamed(Command::new(&upstream).args(&args))
        .map_err(|err| format!("cannot run {}: {err}", upstream.display()))?;
    if let Some(dir) = coverage_dir {
        let dat = dir.join("d.dat");
        fs::write(&dat, lcov_of(&lst_dir)?)
            .map_err(|err| format!("cannot write {}: {err}", dat.display()))?;
    }
    Ok(exit.code().unwrap_or(1))
}

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let code = run().unwrap_or_else(|message| {
        drop(writeln!(io::stderr(), "dx: {message}"));
        1i32
    });
    process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_that_cannot_be_read_is_not_an_empty_report() {
        let failure = lcov_of(Path::new("absent-lst-dir")).unwrap_err();
        assert!(
            failure.starts_with("cannot read absent-lst-dir: "),
            "{failure}"
        );
    }
}
