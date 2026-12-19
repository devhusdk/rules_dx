#![deny(clippy::indexing_slicing, clippy::string_slice)]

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
