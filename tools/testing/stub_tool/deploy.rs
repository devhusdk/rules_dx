use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

fn exit_code(text: &str) -> Option<ExitCode> {
    text.parse::<u8>().ok().map(ExitCode::from)
}

fn beside_exe(name: &str) -> io::Result<PathBuf> {
    let exe = env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| io::Error::other("stub has no parent directory"))?;
    Ok(dir.join(name))
}

fn open(name: &str, append: bool) -> io::Result<File> {
    let path = beside_exe(name)?;
    if append {
        OpenOptions::new().create(true).append(true).open(path)
    } else {
        File::create(path)
    }
}

fn record(args: &[String], append: bool) -> io::Result<()> {
    let mut seen = open("args.txt", append)?;
    for arg in args {
        writeln!(seen, "{arg}")?;
    }
    let mut vars = open("env.txt", append)?;
    for (key, value) in env::vars() {
        writeln!(vars, "{key}={value}")?;
    }
    Ok(())
}

fn nuget(version: &str, exit: ExitCode, args: &[String]) -> io::Result<ExitCode> {
    if args.get(1).is_some_and(|arg| arg == "--version") {
        let mut out = io::stdout().lock();
        writeln!(out, "NuGet Command Line")?;
        writeln!(out, "{}", version.replace('_', "."))?;
        return Ok(ExitCode::SUCCESS);
    }
    record(args, false)?;
    Ok(exit)
}

fn helm(exit: ExitCode, args: &[String]) -> io::Result<ExitCode> {
    let mut log = open("calls.txt", true)?;
    writeln!(log, "{}", args.join(" "))?;
    if args.first().is_some_and(|arg| arg == "package")
        && let Some(dir) = args.get(3)
    {
        drop(File::create(PathBuf::from(dir).join("demo-1.2.3.tgz"))?);
    }
    if args.get(1).is_some_and(|arg| arg == "login") {
        let mut input = Vec::new();
        let _read = io::stdin().read_to_end(&mut input)?;
        log.write_all(&input)?;
    }
    if args.first().is_some_and(|arg| arg == "lint") {
        return Ok(exit);
    }
    Ok(ExitCode::SUCCESS)
}

fn cargo_failure(lines: &[&str]) -> io::Result<ExitCode> {
    let mut err = io::stderr().lock();
    for line in lines {
        writeln!(err, "{line}")?;
    }
    Ok(ExitCode::from(101))
}

pub(crate) fn run(mode: &str, args: &[String]) -> Option<io::Result<ExitCode>> {
    if let Some(code) = mode.strip_prefix("record-").and_then(exit_code) {
        return Some(record(args, false).map(|()| code));
    }
    if let Some(code) = mode.strip_prefix("append-").and_then(exit_code) {
        return Some(record(args, true).map(|()| code));
    }
    if let Some(code) = mode.strip_prefix("helm-").and_then(exit_code) {
        return Some(helm(code, args));
    }
    if let Some((version, code)) = mode
        .strip_prefix("nuget-")
        .and_then(|rest| rest.split_once('-'))
        .and_then(|(version, code)| exit_code(code).map(|code| (version, code)))
    {
        return Some(nuget(version, code, args));
    }
    match mode {
        "npm" => Some(record(args, false).map(|()| ExitCode::SUCCESS)),
        "cargo-uploaded" => {
            let token = env::var("CARGO_REGISTRY_TOKEN").unwrap_or_default();
            let token_line = format!("token {token}");
            Some(cargo_failure(&[
                "error: crate version 0.0.0 is already uploaded",
                &token_line,
            ]))
        }
        "cargo-no-license" => Some(cargo_failure(&["error: no license or license-file"])),
        _ => None,
    }
}
