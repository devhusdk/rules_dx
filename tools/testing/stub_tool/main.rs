use std::env;
use std::io::{self, Write as _};
use std::process::ExitCode;

fn mode() -> Option<String> {
    let me = env::current_exe().ok()?;
    Some(me.file_stem()?.to_string_lossy().into_owned())
}

fn run(args: &[String]) -> Result<ExitCode, io::Error> {
    let name = mode().unwrap_or_default();
    match name.as_str() {
        "argc" => Ok(ExitCode::from(
            u8::try_from(args.len().saturating_add(4)).unwrap_or(u8::MAX),
        )),
        "env-set" => {
            let set = args.first().is_some_and(|var| env::var_os(var).is_some());
            Ok(ExitCode::from(if set { 90 } else { 0 }))
        }
        "verb-order" => Ok(ExitCode::from(if args == ["fix", "-c", "x"] {
            7
        } else {
            1
        })),
        "echo-args" => {
            let mut out = io::stdout().lock();
            for arg in args {
                writeln!(out, "{arg}")?;
            }
            Ok(ExitCode::SUCCESS)
        }
        "lint-fails" => Ok(ExitCode::from(
            if args.first().is_some_and(|a| a == "lint") {
                3
            } else {
                9
            },
        )),
        "succeed" => Ok(ExitCode::SUCCESS),
        "no-such-remote" => {
            writeln!(io::stdout(), "https://github.com/owner/repo.git")?;
            writeln!(io::stderr(), "error: No such remote 'origin'")?;
            Ok(ExitCode::from(2))
        }
        other => {
            writeln!(io::stderr(), "stub_tool: unknown mode {other}")?;
            Ok(ExitCode::from(99))
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    run(&args).unwrap_or(ExitCode::FAILURE)
}
