//! Runs the CI producer modes.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

extern crate alloc;

mod blocker_refs;
mod evidence_inputs;
mod release_cell;
mod test_log_tails;

use std::env;

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((mode, rest)) = args.split_first() else {
        return Err("expected a mode flag".to_owned());
    };
    match mode.as_str() {
        "--evidence-inputs" => evidence_inputs::check(rest),
        "--test-log-tails" => test_log_tails::print(rest),
        "--blocker-refs" => blocker_refs::print(rest),
        "--release-cell" => release_cell::cell(rest),
        other => Err(format!("unknown mode {other}")),
    }
}
