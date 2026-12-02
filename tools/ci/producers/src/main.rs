#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

mod blocker_refs;
mod coverage_shards;
mod evidence_inputs;
mod release_cell;
mod test_log_tails;
mod upgrade_e2e;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((mode, rest)) = args.split_first() else {
        return Err("expected a mode flag".to_owned());
    };
    match mode.as_str() {
        "--evidence-inputs" => evidence_inputs::check(rest),
        "--test-log-tails" => test_log_tails::print(rest),
        "--blocker-refs" => blocker_refs::print(rest),
        "--coverage-shards" => coverage_shards::print(rest),
        "--upgrade-e2e" => upgrade_e2e::e2e(rest),
        "--release-cell" => release_cell::cell(rest),
        other => Err(format!("unknown mode {other}")),
    }
}
