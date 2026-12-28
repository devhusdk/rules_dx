use std::env;
use std::process;

fn run(args: &[String]) -> Result<(), String> {
    let mut stages = args.split(|arg| arg == "--then");
    match (stages.next(), stages.next(), stages.next(), stages.next()) {
        (Some(plan), Some(exec), Some(parse), None) => {
            quality_runner::split::plan_args(plan)?;
            quality_exec::run(exec)?;
            quality_parse::action::parse_args(parse)
        }
        _ => Err("expected a plan, an exec and a parse stage".to_owned()),
    }
}

fn main() {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    process::exit(quality_worker::main_with("quality_step", run, &args));
}
