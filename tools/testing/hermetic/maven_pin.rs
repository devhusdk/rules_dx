//! Re-pins a Maven lock file inside a nested workspace.

use core::time::Duration;
use dx_nested::Case;
use dx_test_wait::Exit;
use std::env;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};

const PIN_DEADLINE: Duration = Duration::from_mins(30);

fn tail(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let skip = text.lines().count().saturating_sub(200);
    text.lines().skip(skip).collect::<Vec<_>>().join("\n")
}

fn consumer(name: &str, committed: &str) -> Result<Case, String> {
    let Ok(rel) = env::var("DX_HERMETIC_MANIFEST") else {
        let case = Case::consumer("consumer_maven_pin", &dx_nested::consumer_maven(name))?;
        case.write("BUILD.bazel", "");
        case.write(name, committed);
        return Ok(case);
    };
    let text = dx_testing::read_text(&dx_testing::resolve_runfiles(&rel));
    let base = env::current_dir().map_err(|error| format!("no runfiles cwd: {error}"))?;
    let manifest = hermetic::parse_manifest(&text, &base)?;
    let source = hermetic::source_tree(&manifest)?;
    let case = dx_nested::case("cpp_rust_pin");
    hermetic::materialize(&manifest, case.root(), &source, "cc")?;
    Ok(case)
}

fn pin(case: &Case, name: &str) -> Result<String, String> {
    let log_path = case.root().with_extension("pin.log");
    let log = File::create(&log_path).map_err(|error| format!("no pin log: {error}"))?;
    let hub = &dx_families::hub("maven")
        .ok_or("no setup.hubs entry maven")?
        .hub;
    let target = format!("@{hub}//:pin");
    let mut command = case.bazel_command(&["run", "--show_progress_rate_limit=5", &target]);
    drop(
        command
            .env("REPIN", "1")
            .env("RJE_VERBOSE", "1")
            .stdout(Stdio::from(
                log.try_clone()
                    .map_err(|error| format!("no pin log: {error}"))?,
            ))
            .stderr(Stdio::from(log)),
    );
    let child = command
        .spawn()
        .map_err(|error| format!("cannot start the pin: {error}"))?;
    let status = match dx_test_wait::exit_within(child, PIN_DEADLINE)
        .map_err(|error| format!("cannot wait for the pin: {error}"))?
    {
        Exit::Exited(status) => status,
        Exit::Killed(_) => {
            return Err(format!(
                "pin exceeded {}s; last output:\n{}",
                PIN_DEADLINE.as_secs(),
                tail(&log_path)
            ));
        }
    };
    if !status.success() {
        return Err(tail(&log_path));
    }
    Ok(dx_testing::read_text(&case.root().join(name)))
}

fn run() -> Result<String, String> {
    let workspace = env::var("BUILD_WORKSPACE_DIRECTORY")
        .map_err(|error| format!("run this tool with `bazel run`: {error}"))?;
    let rel =
        env::var("DX_MAVEN_LOCK").map_err(|error| format!("DX_MAVEN_LOCK is not set: {error}"))?;
    let lock = PathBuf::from(workspace).join(&rel);
    let committed = fs::read_to_string(&lock)
        .map_err(|error| format!("cannot read {}: {error}", lock.display()))?;
    let name = Path::new(&rel)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("DX_MAVEN_LOCK {rel} names no file"))?;
    let pinned = pin(&consumer(name, &committed)?, name)?;
    if !hermetic::lock_differs(&committed, &pinned) {
        return Ok(format!("{rel} is up to date"));
    }
    fs::write(&lock, &pinned)
        .map_err(|error| format!("cannot write {}: {error}", lock.display()))?;
    Ok(format!("{rel} updated"))
}

fn main() -> ExitCode {
    let result = run();
    dx_nested::release();
    match result {
        Ok(line) => {
            drop(writeln!(io::stdout(), "{line}"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            ExitCode::FAILURE
        }
    }
}
