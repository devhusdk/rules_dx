#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_parse::action;
use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    process::exit(quality_worker::main_with(
        "quality_parse",
        action::parse_args,
        &args,
    ));
}
