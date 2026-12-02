//! Fails a stale MODULE.bazel.lock and names what refreshes it:
//! `bazel mod deps --lockfile_mode=update`, then `bazel run //tools/ci/ci_workflow:lock_check -- --origin <same-repo|fork|other> --base <rev>`.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

use dx_process::capture::{Captured, run_captured};

const LOCK: &str = "MODULE.bazel.lock";
const REFRESH_WORKFLOW: &str = ".github/workflows/lock-refresh.yml";
const RECORD: &str = "bazel mod deps --lockfile_mode=update";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    SameRepo,
    Fork,
    Other,
}

fn verdict(stale: bool, origin: Origin, touches_inputs: bool) -> Result<String, String> {
    match (stale, origin, touches_inputs) {
        (false, _, _) => Ok(format!("{LOCK} is current.")),
        (true, Origin::SameRepo, true) => Err(format!(
            "{LOCK} is stale; lock-refresh pushes \"lock: refresh\" to this branch, and ci runs again on it."
        )),
        (true, Origin::SameRepo, false) => Err(format!(
            "{LOCK} is stale, but this pull request changes no input of {REFRESH_WORKFLOW}, so nothing refreshes it. Run `{RECORD}` and commit {LOCK}."
        )),
        (true, Origin::Fork, _) => Err(format!(
            "{LOCK} is stale, and lock-refresh cannot push to a fork. A maintainer checks out this branch with `gh pr checkout`, runs `{RECORD}` and `bazel run //tools/testing:consumer_locks`, and pushes the result."
        )),
        (true, Origin::Other, _) => Err(format!(
            "{LOCK} is stale. Run `{RECORD}` and commit {LOCK}."
        )),
    }
}

fn git(workspace: &Path, args: &[&str]) -> Result<Captured, String> {
    run_captured(
        Command::new("git").arg("-C").arg(workspace).args(args),
        Duration::from_secs(60),
    )
    .map_err(|error| format!("git {}: {error}", args.join(" ")))
}

fn stale(workspace: &Path) -> Result<bool, String> {
    let output = git(workspace, &["diff", "--quiet", "--", LOCK])?;
    match output.code {
        Some(0) => Ok(false),
        Some(1) => Ok(true),
        _ => Err(format!(
            "git diff {LOCK}: {}",
            String::from_utf8_lossy(&output.stderr)
        )),
    }
}

fn touches_inputs(workspace: &Path, base: &str) -> Result<bool, String> {
    let path = workspace.join(REFRESH_WORKFLOW);
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let patterns = ci_workflow::pull_request_paths(&ci_workflow::parse(REFRESH_WORKFLOW, &text)?)?;
    let output = git(workspace, &["diff", "--name-only", base, "HEAD"])?;
    if output.code != Some(0) {
        return Err(format!(
            "git diff --name-only {base} HEAD: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|changed| ci_workflow::path_filter_selects(&patterns, changed)))
}

fn parse_origin(text: &str) -> Result<Origin, String> {
    match text {
        "same-repo" => Ok(Origin::SameRepo),
        "fork" => Ok(Origin::Fork),
        "other" => Ok(Origin::Other),
        other => Err(format!(
            "--origin is {other:?}, want same-repo, fork or other"
        )),
    }
}

fn run() -> Result<String, String> {
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or("run with `bazel run //tools/ci/ci_workflow:lock_check`")?;
    let mut origin = None;
    let mut base = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--origin" => origin = Some(parse_origin(&args.next().unwrap_or_default())?),
            "--base" => base = args.next(),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let origin = origin.ok_or("pass --origin")?;
    let stale = stale(&workspace)?;
    let touches = match (stale, origin, base) {
        (true, Origin::SameRepo, Some(base)) => touches_inputs(&workspace, &base)?,
        (true, Origin::SameRepo, None) => return Err("pass --base for a pull request".to_owned()),
        _ => false,
    };
    verdict(stale, origin, touches)
}

fn main() -> ExitCode {
    match run() {
        Ok(message) => {
            println!("::notice::{message}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("::error::{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fails_every_stale_lock_until_the_refresh_lands() {
        let cases = [
            (false, Origin::Fork, false, true),
            (false, Origin::Other, false, true),
            (true, Origin::SameRepo, true, false),
            (true, Origin::SameRepo, false, false),
            (true, Origin::Fork, true, false),
            (true, Origin::Other, true, false),
        ];
        for (stale, origin, touches, passes) in cases {
            assert_eq!(
                verdict(stale, origin, touches).is_ok(),
                passes,
                "{stale} {origin:?} {touches}"
            );
        }
    }

    #[test]
    fn reads_the_origin() {
        assert_eq!(parse_origin("fork"), Ok(Origin::Fork));
        assert!(parse_origin("main").is_err());
    }
}
