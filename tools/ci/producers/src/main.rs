extern crate alloc;

mod lost_tests;
mod release_cell;

use std::env;

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((mode, rest)) = args.split_first() else {
        return Err("expected a mode flag".to_owned());
    };
    match mode.as_str() {
        "--lost-tests" => lost_tests::check(rest),
        "--release-cell" => release_cell::cell(rest),
        other => Err(format!("unknown mode {other}")),
    }
}
