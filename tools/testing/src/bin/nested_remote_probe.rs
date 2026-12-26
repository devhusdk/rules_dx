use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("get"), None) => {
            let exe = env::current_exe().map_err(|error| format!("own path: {error}"))?;
            let saved = exe.with_file_name("header");
            let header = fs::read_to_string(&saved)
                .map_err(|error| format!("read {}: {error}", saved.display()))?;
            let (name, value) = header
                .trim()
                .split_once('=')
                .ok_or("the header must look like name=value")?;
            writeln!(io::stdout(), "{{\"headers\":{{\"{name}\":[\"{value}\"]}}}}")
                .map_err(|error| format!("print the headers: {error}"))
        }
        (Some("write"), Some(path)) => {
            fs::write(&path, "written").map_err(|error| format!("write {path}: {error}"))
        }
        _ => Err("usage: nested_remote_probe get | write <path>".to_owned()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            drop(writeln!(io::stderr(), "nested_remote_probe: {error}"));
            ExitCode::FAILURE
        }
    }
}
