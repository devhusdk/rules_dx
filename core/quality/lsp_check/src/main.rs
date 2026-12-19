#![deny(clippy::indexing_slicing, clippy::string_slice)]

use lsp_check::entry;
use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    process::exit(entry::run_process(&args));
}
