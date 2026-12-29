use dx_testing::CommandExt as _;
use dx_update::backend::UV_VERSION_LINE;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{self, Command, ExitCode};

fn write(path: &str, text: &str) -> Result<(), String> {
    dx_atomic_fs::write_scratch(Path::new(path), text.as_bytes())
        .map_err(|error| format!("write {path}: {error}"))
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
    let mut command = Command::new(bin);
    let armed = command
        .arg(format!("-repo_root={}", cwd.display()))
        .args(excludes.split(' ').filter(|part| !part.is_empty()));
    let moded = if target.ends_with("dx:generate_check") {
        armed.arg("-mode=diff")
    } else {
        armed
    };
    let status = moded
        .args(args.iter().skip_while(|arg| *arg != "--").skip(1))
        .run_status()
        .map_err(|error| format!("run gazelle: {error}"))?;
    Ok(Some(status.code().unwrap_or(1)))
}

fn logged(args: &[String]) -> Result<Option<i32>, String> {
    if let Ok(log) = env::var("DX_FAKE_BAZEL_LOG")
        && !log.is_empty()
    {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .map_err(|error| format!("open {log}: {error}"))?;
        writeln!(file, "{} ", args.join(" ")).map_err(|error| format!("write {log}: {error}"))?;
    }
    let mod_only = env::var("DX_FAKE_BAZEL_MOD_ONLY").is_ok_and(|value| !value.is_empty());
    if mod_only && !args.iter().any(|arg| arg == "mod" || arg == "--version") {
        return Ok(Some(2));
    }
    Ok(None)
}

fn bazel(args: &[String]) -> Result<Option<i32>, String> {
    if let Some(code) = logged(args)? {
        return Ok(Some(code));
    }
    if matches!(args, [flag] if flag == "--version")
        && let Ok(pin) = fs::read_to_string(".bazelversion")
    {
        let version = pin.trim().rsplit('/').next().unwrap_or_default();
        writeln!(io::stdout(), "bazel {version}")
            .map_err(|error| format!("write stdout: {error}"))?;
        return Ok(Some(0));
    }
    if args.iter().any(|arg| arg == "graph") {
        writeln!(io::stdout(), "{{\"dependencies\":[]}}")
            .map_err(|error| format!("write stdout: {error}"))?;
        return Ok(Some(0));
    }
    if let Some(code) = gazelle(args)? {
        return Ok(Some(code));
    }
    if let Ok(intended) = env::var("DX_GENERATE_INTENDED")
        && !intended.is_empty()
    {
        let mode = env::var("DX_GENERATE_MODE").unwrap_or_else(|_| "default".into());
        let unresolved = env::var("DX_FAKE_UNRESOLVED").unwrap_or_default();
        let list = env::var("DX_GENERATE_LIST_UNRESOLVED").unwrap_or_default();
        if !unresolved.is_empty() && list != "1" {
            if list != "next-run" {
                writeln!(
                    io::stderr(),
                    "Generation failed:\nunresolved import {unresolved}"
                )
                .map_err(|error| format!("write stderr: {error}"))?;
            }
            write(
                &intended,
                &format!(
                    "{{\"mode\":\"{mode}\",\"result\":\"failed\",\"scopes\":[{{\"value\":\"//...\",\"results_complete\":false}}],\"errors\":[{{\"language\":\"python\",\"kind\":\"unresolved_import\",\"message\":\"unresolved import {unresolved}\",\"package\":\"\",\"import\":\"{unresolved}\"}}]}}"
                ),
            )?;
            return Ok(Some(1));
        }
        let mapped = fs::read_to_string("BUILD.bazel")
            .is_ok_and(|text| text.contains(&format!("resolve python {unresolved} ")));
        let notices = if unresolved.is_empty() || mapped {
            String::new()
        } else {
            format!("{{\"path\":\"BUILD.bazel\",\"message\":\"unresolved import {unresolved}\"}}")
        };
        write(
            &intended,
            &format!(
                "{{\"mode\":\"{mode}\",\"result\":\"clean\",\"scopes\":[{{\"value\":\"//...\",\"results_complete\":true}}],\"files\":[],\"dep_notices\":[{notices}],\"ignored_imports\":[]}}"
            ),
        )?;
    }
    if let Ok(imported) = env::var("DX_FAKE_IMPORT")
        && let Some(out) = args.iter().skip_while(|arg| *arg != "--out").nth(1)
    {
        write(out, &imported)?;
        return Ok(Some(0));
    }
    if args.iter().any(|arg| arg == "generate-lockfile") {
        write("Cargo.lock", "# lock\n")?;
    }
    if let [.., verb, option, dir] = args
        && verb == "get"
        && option == "--directory"
    {
        let lock = Path::new(dir).join("pubspec.lock");
        write(&lock.to_string_lossy(), "packages: {}\n")?;
    }
    let joined = format!(" {} ", args.join(" "));
    let uv_like = joined.contains(" uv ") || joined.contains("uv_lock") || joined.contains("/uv");
    match (joined.contains("pnpm"), uv_like) {
        (true, _) if args.iter().any(|arg| arg == "--frozen-lockfile") => {}
        (true, _) => write("pnpm-lock.yaml", "lockfileVersion: 9\n")?,
        (false, true) => write("uv.lock", "version = 1\n")?,
        (false, false) => {}
    }
    Ok(None)
}

fn uv(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("--version") => {
            writeln!(io::stdout(), "{UV_VERSION_LINE}")
                .map_err(|error| format!("write stdout: {error}"))?;
        }
        Some("lock") => {
            let empty = fs::metadata("uv.lock").map_or(true, |meta| meta.len() == 0);
            if empty {
                write("uv.lock", "version = 1\n")?;
            }
        }
        None | Some(_) => {}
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
