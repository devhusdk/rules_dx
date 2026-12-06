//! Command-line entry point of the `AppImage` packer.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
use std::env;
use std::ffi::OsStr;
use std::path::Path;
use std::process;

const SUBCOMMAND: &str = "appimage_packer";
const EXIT_USAGE: i32 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut rest = env::args_os();
    let argv0 = rest.next().unwrap_or_default();
    if Path::new(&argv0).file_stem() == Some(OsStr::new(appimage_packer::FILE_COMMAND)) {
        process::exit(i32::from(appimage_packer::refuse_file()));
    }
    if rest.next().is_none_or(|arg| arg != SUBCOMMAND) {
        eprintln!("{SUBCOMMAND}: the first argument must be {SUBCOMMAND}");
        process::exit(EXIT_USAGE);
    }
    let args: Vec<String> = rest.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(i32::from(appimage_packer::run(&args)));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
