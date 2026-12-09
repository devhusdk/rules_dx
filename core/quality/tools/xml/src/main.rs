#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: thin shim, issue: 2321
use quality_xml_check as xml_check;
use std::env;
use std::process;
fn main() {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    process::exit(xml_check::run_process(&args));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 2321
