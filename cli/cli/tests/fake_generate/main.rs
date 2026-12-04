//! Fake bazel and uv for the dx generate tests.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{self, Command, ExitCode};

fn write(path: &str, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("write {path}: {error}"))
}

fn gazelle(args: &[String]) -> Result<Option<i32>, String> {
    let Some(bin) = env::var("DX_FAKE_GAZELLE")
        .ok()
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    let Some(target) = args
        .iter()
        .find(|arg| arg.ends_with("dx:generate") || arg.ends_with("dx:generate_check"))
    else {
        return Ok(None);
    };
    let cwd = env::current_dir().map_err(|error| format!("current dir: {error}"))?;
    let excludes = env::var("DX_FAKE_GAZELLE_ARGS").unwrap_or_default();
    let mut flags = vec![format!("-repo_root={}", cwd.display())];
    flags.extend(
        excludes
            .split(' ')
            .filter(|arg| !arg.is_empty())
            .map(str::to_owned),
    );
    if target.ends_with("dx:generate_check") {
        flags.push("-mode=diff".to_owned());
    }
    flags.extend(args.iter().skip_while(|arg| *arg != "--").skip(1).cloned());
    let status = Command::new(bin)
        .args(&flags)
        .status()
        .map_err(|error| format!("run gazelle: {error}"))?;
    Ok(Some(status.code().unwrap_or(1)))
}

fn bazel(args: &[String]) -> Result<Option<i32>, String> {
    if let Some(code) = gazelle(args)? {
        return Ok(Some(code));
    }
    if let Ok(intended) = env::var("DX_GENERATE_INTENDED")
        && !intended.is_empty()
    {
        let mode = env::var("DX_GENERATE_MODE").unwrap_or_else(|_| "default".into());
        write(
            &intended,
            &format!(
                "{{\"mode\":\"{mode}\",\"result\":\"clean\",\"scopes\":[{{\"value\":\"//...\",\"results_complete\":true}}],\"files\":[],\"ignored_imports\":[]}}"
            ),
        )?;
    }
    if env::var("CARGO_BAZEL_REPIN").is_ok_and(|value| !value.is_empty()) {
        write("Cargo.lock", "# lock\n")?;
    }
    let joined = format!(" {} ", args.join(" "));
    let lock = if joined.contains("pnpm") {
        Some(("pnpm-lock.yaml", "lockfileVersion: 9\n"))
    } else if joined.contains(" uv ") || joined.contains("uv_lock") || joined.contains("/uv") {
        Some(("uv.lock", "version = 1\n"))
    } else {
        None
    };
    if let Some((path, text)) = lock {
        write(path, text)?;
    }
    Ok(None)
}

fn uv(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("--version") => writeln!(io::stdout(), "uv 0.13.7")
            .map_err(|error| format!("print version: {error}"))?,
        Some("lock") => {
            let empty = fs::metadata("uv.lock").map_or(true, |meta| meta.len() == 0);
            if empty {
                write("uv.lock", "version = 1\n")?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut argv = env::args();
    let program = argv.next().unwrap_or_default();
    let params: Vec<String> = argv.collect();
    let name = Path::new(&program)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    let ran = match name {
        "bazel" => bazel(&params),
        "uv" => uv(&params).map(|()| None),
        _ => Ok(None),
    };
    match ran {
        Ok(Some(code)) => process::exit(code),
        Ok(None) => ExitCode::SUCCESS,
        Err(error) => {
            drop(writeln!(io::stderr(), "fake_generate: {error}"));
            ExitCode::FAILURE
        }
    }
}
