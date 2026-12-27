use std::path::PathBuf;

use dx_lock::{Error, MarkedSet, RESOLVER_TIMEOUT, Scratch, run_marked};
use std::ffi::OsString;

pub const TOOL_FLAGS: [&str; 3] = ["--julia", "--script", "--generator"];

#[inline]
pub fn resolve(
    [julia, script, generator]: &[PathBuf; 3],
    set: &MarkedSet,
    scratch: &Scratch,
) -> Result<(), Error> {
    let mut depots = scratch.tmp().join("depot").into_os_string();
    depots.push(if cfg!(windows) { ";" } else { ":" });
    let mode: &[OsString] = if set.upgrade.is_some() {
        &["upgrade".into()]
    } else {
        &["lock".into()]
    };
    let mut command = scratch.command(julia);
    let _output: Vec<u8> = Scratch::run(
        command
            .env("JULIA_DEPOT_PATH", depots)
            .env("JULIA_PKG_PRECOMPILE_AUTO", "0")
            .arg("--startup-file=no")
            .arg(script)
            .arg(generator)
            .arg(scratch.set())
            .args(mode)
            .args(set.upgrade.iter().flatten()),
        RESOLVER_TIMEOUT,
    )?;
    Ok(())
}

#[must_use]
#[inline]
pub fn run_process(argv: &[String]) -> i32 {
    run_marked("julia_lock", "julia", TOOL_FLAGS, argv, resolve)
}
