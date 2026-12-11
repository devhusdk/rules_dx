use std::env;
use std::fs::{self, File, OpenOptions};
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

fn log_line(name: &str, args: &[String], append: bool) -> io::Result<()> {
    writeln!(open(name, append)?, "{}", args.join(" "))
}

fn log_env(name: &str) -> io::Result<()> {
    let mut vars = open(name, false)?;
    for (key, value) in env::vars() {
        writeln!(vars, "{key}={value}")?;
    }
    Ok(())
}

fn flag_value<'a>(flag: &str, args: &'a [String]) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1].as_str())
}

fn fail_with(line: &str) -> io::Result<ExitCode> {
    writeln!(io::stdout(), "{line}")?;
    Ok(ExitCode::FAILURE)
}

fn api_extractor(args: &[String]) -> io::Result<ExitCode> {
    drop(open("extractor-ran", false)?);
    let config = fs::read_to_string(flag_value("--config", args).unwrap_or_default())?;
    let folder = config
        .split_once("\"reportFolder\":\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(value, _)| value.replace("\\\\", "\\"))
        .ok_or_else(|| io::Error::other("no reportFolder"))?;
    fs::create_dir_all(&folder)?;
    let staged = env::current_dir()?
        .components()
        .any(|part| part.as_os_str() == "staged");
    let api = if staged { "b" } else { "a" };
    fs::write(
        PathBuf::from(folder).join("pkg.api.md"),
        format!("export function {api}\n"),
    )?;
    Ok(ExitCode::SUCCESS)
}

fn twine(fail_check: bool, args: &[String]) -> io::Result<ExitCode> {
    if !fail_check {
        log_line("argv", args, true)?;
    } else if args.first().is_some_and(|arg| arg == "check") {
        return Ok(ExitCode::FAILURE);
    } else {
        drop(open("uploaded", false)?);
    }
    Ok(ExitCode::SUCCESS)
}

fn attest(args: &[String]) -> io::Result<ExitCode> {
    for file in args.iter().skip(1) {
        drop(File::create(format!("{file}.publish.attestation"))?);
    }
    Ok(ExitCode::SUCCESS)
}

fn semver_checks(args: &[String]) -> io::Result<ExitCode> {
    log_line("args", args, false)?;
    if let Some(root) = flag_value("--baseline-root", args) {
        fs::copy(
            PathBuf::from(root).join("Cargo.toml"),
            beside_exe("exported")?,
        )
        .map(drop)?;
    }
    fail_with("--- failure pub_function_missing: pub fn removed or renamed ---")
}

fn apitool(args: &[String]) -> io::Result<ExitCode> {
    log_line("args", args, false)?;
    log_env("env")?;
    if let Some(dest) = flag_value("--report-file-path", args) {
        fs::copy(beside_exe("report.json")?, dest).map(drop)?;
    }
    Ok(ExitCode::SUCCESS)
}

fn flutter_dart(args: &[String]) -> io::Result<ExitCode> {
    let shim = if cfg!(windows) {
        "flutter.bat"
    } else {
        "flutter"
    };
    if beside_exe("../../..")?.join(shim).is_file()
        && let Some(root) = env::var_os("FLUTTER_ROOT")
    {
        fs::write(PathBuf::from(root).join("seen"), "shim")?;
    }
    apitool(args)
}

fn apicompat(args: &[String]) -> io::Result<ExitCode> {
    log_line("args", args, false)?;
    log_env("env")?;
    fail_with(
        "CP0002: Member 'void Demo.Api.Hello()' exists on [Baseline] lib/net10.0/Demo.dll but not on lib/net10.0/Demo.dll",
    )
}

fn apidiff(args: &[String]) -> io::Result<ExitCode> {
    log_line("args", args, true)?;
    if args.iter().any(|arg| arg == "-w") {
        return Ok(ExitCode::SUCCESS);
    }
    let mut out = io::stdout().lock();
    writeln!(out, "Incompatible changes:")?;
    writeln!(out, "- Hello: removed")?;
    Ok(ExitCode::SUCCESS)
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
        "api-extractor" => Some(api_extractor(args)),
        "twine" => Some(twine(false, args)),
        "twine-check-fails" => Some(twine(true, args)),
        "attest" => Some(attest(args)),
        "griffe" => Some(log_line("args", args, false).and_then(|()| {
            fail_with("src/pkg/__init__.py:1: pkg.hello: Public object was removed")
        })),
        "apicompat" => Some(apicompat(args)),
        "semver-checks" => Some(semver_checks(args)),
        "apidiff" => Some(apidiff(args)),
        "apitool" => Some(apitool(args)),
        "dart" => Some(flutter_dart(args)),
        "cargo-no-license" => Some(cargo_failure(&["error: no license or license-file"])),
        _ => None,
    }
}
