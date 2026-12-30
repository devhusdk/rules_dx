use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        writeln!(io::stderr().lock(), "rust-lld fake: {error}").unwrap_or_default();
        ExitCode::FAILURE
    })
}

fn run() -> io::Result<ExitCode> {
    let args: Vec<String> = env::args().skip(1).collect();
    let variable = |name| env::var(name).map_err(io::Error::other);
    let mut log = format!("{}\n", env::current_dir()?.display());
    for arg in &args {
        log.push_str(arg);
        log.push('\n');
    }
    for path in args.iter().filter_map(|arg| arg.strip_prefix('@')) {
        log.push_str(&fs::read_to_string(path)?);
    }
    let copies = PathBuf::from("bazel-out/bin/_dx_link/dx");
    if copies.is_dir() {
        let mut objects = Vec::new();
        for entry in fs::read_dir(copies)? {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "o") {
                objects.push(path);
            }
        }
        objects.sort();
        for object in objects {
            log.push_str(&fs::read_to_string(object)?);
        }
    }
    fs::write(variable("DX_LOG")?, log)?;
    let code = variable("DX_EXIT")?
        .parse::<u8>()
        .map_err(io::Error::other)?;
    Ok(ExitCode::from(code))
}
