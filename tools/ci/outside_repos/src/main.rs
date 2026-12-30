use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

use outside_repos::{REPO_TIMEOUT, Runner, STEP_TIMEOUT};

const USAGE: &str = "usage: outside_repos_bin --list FILE --dx FILE --rules-dx DIR --out DIR [--scratch DIR] [--only NAME]...";

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            drop(writeln!(io::stderr(), "dx-ci: {message}"));
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<bool, String> {
    if let Some(dir) = env::var_os("BUILD_WORKING_DIRECTORY") {
        env::set_current_dir(&dir)
            .map_err(|error| format!("cannot enter {}: {error}", dir.display()))?;
    }
    let (mut list, mut dx, mut rules_dx, mut out, mut scratch) = (None, None, None, None, None);
    let mut only = Vec::new();
    let mut args = env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match flag.as_str() {
            "--list" => list = Some(value),
            "--dx" => dx = Some(value),
            "--rules-dx" => rules_dx = Some(value),
            "--out" => out = Some(value),
            "--scratch" => scratch = Some(value),
            "--only" => only.push(value),
            _ => return Err(USAGE.to_owned()),
        }
    }
    let list = list.ok_or(USAGE)?;
    let text = fs::read_to_string(&list).map_err(|error| format!("read {list}: {error}"))?;
    let repos = outside_repos::select(outside_repos::parse_list(&text)?, &only)?;
    let out = out.ok_or(USAGE)?;
    fs::create_dir_all(&out).map_err(|error| format!("create {out}: {error}"))?;
    let runner = Runner {
        dx: absolute(&dx.ok_or(USAGE)?)?,
        rules_dx: absolute(&rules_dx.ok_or(USAGE)?)?,
        out: absolute(&out)?,
        path: env::var_os("PATH").unwrap_or_default(),
        runner_environment: env::var_os("RUNNER_ENVIRONMENT"),
        android_home: env::var_os("ANDROID_HOME"),
        scratch: scratch.as_deref().map(absolute).transpose()?,
        step_timeout: STEP_TIMEOUT,
        repo_timeout: REPO_TIMEOUT,
        wait: outside_repos::wait_within,
        settle: outside_repos::dump_grace,
    };
    Ok(runner.run(&repos)?.passed())
}

fn absolute(path: &str) -> Result<PathBuf, String> {
    fs::canonicalize(path)
        .map(|found| dx_path_core::without_verbatim(&found))
        .map_err(|error| format!("{path}: {error}"))
}
