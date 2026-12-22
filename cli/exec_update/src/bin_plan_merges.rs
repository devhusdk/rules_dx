use std::env;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let (Some((base, branches)), Some(output)) = (args.split_first(), env::var_os("GITHUB_OUTPUT"))
    else {
        eprintln!("usage: GITHUB_OUTPUT=<file> plan_merges <base branch> <update branch>...");
        return ExitCode::FAILURE;
    };
    match dx_exec_update::plan_merges(base, branches, Path::new(&output)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("plan_merges: {error}");
            ExitCode::FAILURE
        }
    }
}
