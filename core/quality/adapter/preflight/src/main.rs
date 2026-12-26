use quality_terraform_preflight::run_process;
use std::env;
use std::process;

fn main() {
    let args: Vec<_> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    process::exit(run_process(&args));
}
