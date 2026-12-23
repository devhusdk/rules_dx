use quality_runner::entry;
use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args().skip(2).collect();
    process::exit(quality_worker::main_with("quality_runner", run, &args));
}

fn run(args: &[String]) -> Result<(), String> {
    for invocation in entry::invocations(args, &["--output", "--shard"])? {
        entry::run_request(
            &invocation.request,
            invocation.flags.required("--output")?,
            invocation.flags.optional("--shard"),
            quality_spawn::spawn,
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}
