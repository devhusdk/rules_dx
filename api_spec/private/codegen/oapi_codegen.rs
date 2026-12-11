use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_process_core::capture::run_captured;

const GENERATE_TIMEOUT: Duration = Duration::from_mins(30);

#[derive(Debug, PartialEq)]
struct Args {
    go: PathBuf,
    out: PathBuf,
    rest: Vec<String>,
    tool: PathBuf,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let [go, tool, out, rest @ ..] = args else {
        return Err("usage: dx oapi_codegen GO OAPI_CODEGEN OUT [ARG...]".to_owned());
    };
    Ok(Args {
        go: PathBuf::from(go),
        out: PathBuf::from(out),
        rest: rest.to_vec(),
        tool: PathBuf::from(tool),
    })
}

fn scratch_dir(cwd: &Path, out: &Path) -> PathBuf {
    let mut name = out.as_os_str().to_owned();
    name.push(".scratch");
    cwd.join(name)
}

fn go_dir(cwd: &Path, go: &Path) -> Result<PathBuf, String> {
    cwd.join(go)
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("{} has no parent directory", go.display()))
}

fn generate(args: &Args, cwd: &Path, scratch: &Path) -> Result<i32, String> {
    let home = scratch.join("home");
    let cache = scratch.join("gocache");
    for dir in [&home, &cache] {
        fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    }
    let output = run_captured(
        Command::new(cwd.join(&args.tool))
            .env("PATH", go_dir(cwd, &args.go)?)
            .env("HOME", &home)
            .env("GOCACHE", &cache)
            .arg("-o")
            .arg(&args.out)
            .args(&args.rest),
        GENERATE_TIMEOUT,
    )
    .map_err(|error| format!("{}: {error}", args.tool.display()))?;
    let _shown: io::Result<()> = io::stdout().write_all(&output.stdout);
    let _ignored: io::Result<()> = io::stderr().write_all(&output.stderr);
    Ok(match output.code {
        Some(code) => u8::try_from(code).map_or(1, i32::from),
        None => 1,
    })
}

fn run(args: &[String]) -> Result<i32, String> {
    let parsed = parse(args)?;
    let cwd = env::current_dir().map_err(|error| format!("current directory: {error}"))?;
    let scratch = scratch_dir(&cwd, &parsed.out);
    let result = generate(&parsed, &cwd, &scratch);
    let removed = match fs::remove_dir_all(&scratch) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(format!("{}: {error}", scratch.display()))
        }
        _ => Ok(()),
    };
    let code = result?;
    removed?;
    Ok(code)
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    run(args).unwrap_or_else(|message| {
        eprintln!("oapi_codegen: {message}");
        1i32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn parse_takes_go_tool_out_and_the_generator_arguments() {
        let args = parse(&strings(&[
            "sdk/bin/go",
            "tool",
            "pkg/out.go",
            "-package",
            "p",
        ]))
        .expect("parse");
        assert_eq!(
            args,
            Args {
                go: PathBuf::from("sdk/bin/go"),
                out: PathBuf::from("pkg/out.go"),
                rest: strings(&["-package", "p"]),
                tool: PathBuf::from("tool"),
            }
        );
    }

    #[test]
    fn parse_rejects_a_short_command_line() {
        let error = parse(&strings(&["go", "tool"])).expect_err("usage");
        assert!(error.starts_with("usage:"), "{error}");
    }

    #[test]
    fn scratch_dir_sits_beside_the_output() {
        assert_eq!(
            scratch_dir(Path::new("/root"), Path::new("bin/pkg/out.go")),
            PathBuf::from("/root/bin/pkg/out.go.scratch")
        );
    }

    #[test]
    fn go_dir_is_absolute() {
        assert_eq!(
            go_dir(Path::new("/root"), Path::new("external/sdk/bin/go")).expect("dir"),
            PathBuf::from("/root/external/sdk/bin")
        );
    }
}
