use std::env;
use std::process;

fn main() {
    process::exit(dx_release_tools::release_tool_run(
        &env::args().collect::<Vec<_>>(),
    ));
}
