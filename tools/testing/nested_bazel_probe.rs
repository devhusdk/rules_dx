use std::process::ExitCode;

use dx_nested as nested;
use dx_nested_fixtures::{PROBE_MODULE, PROBE_QUERY, PROBE_REPO_RULE};

const EXTRACTING: &str = "Extracting Bazel installation";

fn server_pid(case: &nested::Case, version: &str) -> Result<(String, bool), String> {
    for (file, text) in [
        (".bazelversion", version),
        ("MODULE.bazel", PROBE_MODULE),
        ("BUILD.bazel", ""),
        ("probe.bzl", PROBE_REPO_RULE),
    ] {
        std::fs::write(case.join(file), text).map_err(|error| format!("write {file}: {error}"))?;
    }
    let info = case.bazel(&["info", "server_pid"]);
    if !info.status.success() {
        return Err(info.combined());
    }
    if case.servers().len() != 1 {
        return Err("one server per test binary".to_owned());
    }
    let extracted = info.combined().contains(EXTRACTING);
    Ok((info.stdout.trim().to_owned(), extracted))
}

fn fetched(case: &nested::Case) -> Result<Vec<String>, String> {
    case.use_fixture_lock("probe");
    let log = case.join("rules.log");
    let flag = format!("--experimental_workspace_rules_log_file={}", log.display());
    let mut args = PROBE_QUERY.to_vec();
    args.insert(1, &flag);
    let query = case.bazel(&args);
    if !query.status.success() {
        return Err(query.combined());
    }
    match std::fs::read(&log) {
        Ok(bytes) => Ok(nested::record::contexts(&bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("read {}: {error}", log.display())),
    }
}

fn run() -> Result<String, String> {
    let version = std::env::var("DX_PROBE_BAZEL_VERSION")
        .map_err(|error| format!("DX_PROBE_BAZEL_VERSION must name the Bazel version: {error}"))?;
    let case = nested::case("probe");
    let (first, extracted) = server_pid(&case, &version)?;
    let fetched = fetched(&case)?;
    let (second, _) = server_pid(&nested::case("probe_renamed"), &version)?;
    if first != second {
        return Err(format!("cases must share one server: {first} != {second}"));
    }
    Ok(format!(
        "server_pid={second}\nextracted={extracted}\nfetched={}\n",
        fetched.join(" ")
    ))
}

fn main() -> ExitCode {
    match run() {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("nested_bazel_probe: {error}");
            ExitCode::FAILURE
        }
    }
}
