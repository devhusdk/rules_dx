#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;

fn main() {
    process::exit(dx_release_notice::notice_tool_run(
        &env::args().collect::<Vec<_>>(),
    ));
}
