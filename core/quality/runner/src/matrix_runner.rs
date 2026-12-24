use quality_request::entry::invocations;
use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args().skip(2).collect();
    process::exit(quality_worker::main_with("quality_runner", run, &args));
}

fn run(args: &[String]) -> Result<(), String> {
    for invocation in invocations(args, &["--output", "--shard"])? {
        quality_runner_live::run(
            &invocation.request,
            invocation.flags.required("--output")?,
            invocation.flags.optional("--shard"),
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}
