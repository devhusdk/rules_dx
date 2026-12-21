use std::env;
use std::process::ExitCode;

const LOADED_LIBRARY: &str = "rustc_driver.dll";

fn main() -> ExitCode {
    let search_path = env::var_os("PATH").unwrap_or_default();
    if env::split_paths(&search_path).any(|dir| dir.join(LOADED_LIBRARY).is_file()) {
        ExitCode::SUCCESS
    } else {
        eprintln!("{LOADED_LIBRARY} is in no PATH directory");
        ExitCode::FAILURE
    }
}
