#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod lst;

use dx_path_resolve::Resolver;
use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};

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
    let command_line = std::iter::once(upstream.as_os_str().to_owned())
        .chain(args.iter().map(OsString::from))
        .collect();
    let cwd = env::current_dir().map_err(|err| format!("no working directory: {err}"))?;
    let spec = StreamSpec::new(
        command_line,
        cwd,
        EnvPolicy::Inherited { extra: Vec::new() },
        lifecycle::stream_group(),
    );
    let outcome = lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None)
        .map_err(|err| format!("cannot run {}: {err}", upstream.display()))?;
    if let Some(dir) = coverage_dir {
        let dat = dir.join("d.dat");
        fs::write(&dat, lcov_of(&lst_dir))
            .map_err(|err| format!("cannot write {}: {err}", dat.display()))?;
    }
    Ok(match outcome {
        StreamOutcome::Exited(exit) => exit.code().unwrap_or(1),
        _ => 1,
    })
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
