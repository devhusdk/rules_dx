#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;

fn main() {
    process::exit(dx_deploy_tools::deploy_tool_main(
        &env::args().collect::<Vec<_>>(),
    ));
}
