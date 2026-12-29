use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::{self, Command, ExitCode};
use std::thread;

use dx_process_core::capture::run_checked;
use serde::Deserialize;
use serde::de::DeserializeOwned;

const LOCAL_TESTS: usize = 200;
const POLL_EVERY: Duration = Duration::from_secs(30);
const API_TIMEOUT: Duration = Duration::from_mins(2);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            note(&message);
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    if let Some(dir) = env::var_os("BUILD_WORKSPACE_DIRECTORY") {
        env::set_current_dir(&dir)
            .map_err(|error| format!("cannot enter {}: {error}", dir.display()))?;
    }
    let mut args = env::args().skip(1);
    let pull = args
        .next()
        .and_then(|number| number.parse::<u64>().ok())
        .ok_or("usage: land <pull request number> [test patterns]")?;
    let extra: Vec<String> = args.collect();
    if !affected_tests::git(&["status", "--porcelain"])?.is_empty() {
        return Err("commit or remove your uncommitted changes first".to_owned());
    }
    let mut tested = passed_earlier(pull)?;
    let head = loop {
        fetch_main()?;
        let _merged = affected_tests::git(&["merge", "--no-edit", "origin/main"])?;
        step("bazel", &["run", "//cli/cli:dx", "--", "generate"])?;
        let _pushed = affected_tests::git(&["push", "origin", "HEAD"])?;
        let head = affected_tests::git(&["rev-parse", "HEAD"])?
            .trim()
            .to_owned();
        test(pull, &head, tested.as_deref(), &extra)?;
        fetch_main()?;
        if affected_tests::git(&["merge-base", "--is-ancestor", "origin/main", "HEAD"]).is_ok() {
            break head;
        }
        tested = Some(head);
        note("main moved while its merge was tested; testing what both changes reach");
    };
    step(
        "gh",
        &[
            "api",
            "-X",
            "PUT",
            &format!("repos/{{owner}}/{{repo}}/pulls/{pull}/merge"),
            "-f",
            "merge_method=squash",
            "-f",
            &format!("sha={head}"),
        ],
    )
}

fn fetch_main() -> Result<(), String> {
    affected_tests::git(&["fetch", "--no-tags", "origin", "main"]).map(drop)
}

fn test(pull: u64, head: &str, tested: Option<&str>, extra: &[String]) -> Result<(), String> {
    let ours;
    let theirs;
    let (tests, needs_extra) = match tested {
        None => {
            [ours] = affected_tests::since_each(["origin/main"])?;
            (ours.tests.iter().map(String::as_str).collect(), true)
        }
        Some(base) => {
            [ours, theirs] = affected_tests::since_each(["origin/main", base])?;
            affected_tests::retest(&ours, &theirs)
        }
    };
    if needs_extra && extra.is_empty() && !ours.unfollowed.is_empty() {
        return Err(format!(
            "no target shows what these affect, so pass the tests of their language or folder: {}",
            ours.unfollowed.join(" ")
        ));
    }
    let extra = if needs_extra { extra } else { &[] };
    let patterns: Vec<&str> = tests
        .into_iter()
        .chain(extra.iter().map(String::as_str))
        .collect();
    if patterns.is_empty() {
        Ok(())
    } else if extra.is_empty() && patterns.len() <= LOCAL_TESTS {
        test_here(&patterns)
    } else {
        test_on_github(pull, head, &affected_tests::scope(&patterns))
    }
}

fn test_here(patterns: &[&str]) -> Result<(), String> {
    let file = env::temp_dir().join(format!("land-{}.txt", process::id()));
    fs::write(&file, patterns.join("\n"))
        .map_err(|error| format!("write {}: {error}", file.display()))?;
    let done = step(
        "bazel",
        &[
            "test",
            "--keep_going",
            "--skip_incompatible_explicit_targets",
            &format!("--target_pattern_file={}", file.display()),
        ],
    );
    fs::remove_file(&file).map_err(|error| format!("remove {}: {error}", file.display()))?;
    done
}

#[derive(Deserialize)]
struct Dispatched {
    workflow_run_id: u64,
    html_url: String,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<WorkflowRun>,
}

#[derive(Deserialize)]
struct WorkflowRun {
    id: u64,
    html_url: String,
    display_title: String,
    head_sha: String,
    status: String,
    conclusion: Option<String>,
}

fn branch() -> Result<String, String> {
    let name = affected_tests::git(&["rev-parse", "--abbrev-ref", "HEAD"])?;
    Ok(name.trim().to_owned())
}

fn passed_earlier(pull: u64) -> Result<Option<String>, String> {
    let title = format!("evidence land-{pull}");
    let listed: Runs = api(&[&format!(
        "repos/{{owner}}/{{repo}}/actions/workflows/evidence.yml/runs?event=workflow_dispatch&per_page=100&branch={}",
        branch()?
    )])?;
    let Some(run) = listed.workflow_runs.into_iter().find(|run| {
        run.display_title == title
            && affected_tests::git(&["merge-base", "--is-ancestor", &run.head_sha, "HEAD"]).is_ok()
    }) else {
        return Ok(None);
    };
    note(&format!(
        "an earlier run tests {}: {}",
        run.head_sha, run.html_url
    ));
    let conclusion = conclusion_of(run.id, &run.head_sha)?;
    Ok((conclusion == "success").then_some(run.head_sha))
}

fn test_on_github(pull: u64, head: &str, scope: &str) -> Result<(), String> {
    let run: Dispatched = api(&[
        "-X",
        "POST",
        "repos/{owner}/{repo}/actions/workflows/evidence.yml/dispatches",
        "-f",
        &format!("ref={}", branch()?),
        "-f",
        "inputs[task]=test",
        "-f",
        "inputs[platforms]=[\"linux_x86_64\"]",
        "-f",
        &format!("inputs[concurrency_key]=land-{pull}"),
        "-f",
        &format!("inputs[scope]={scope}"),
        "-F",
        "return_run_details=true",
    ])?;
    note(&format!("testing {head} in {}", run.html_url));
    let conclusion = conclusion_of(run.workflow_run_id, head)?;
    (conclusion == "success")
        .then_some(())
        .ok_or_else(|| format!("{}: {conclusion}", run.html_url))
}

fn conclusion_of(id: u64, head: &str) -> Result<String, String> {
    loop {
        let run: WorkflowRun = api(&[&format!("repos/{{owner}}/{{repo}}/actions/runs/{id}")])?;
        if run.head_sha != head {
            return Err(format!(
                "{} tests {}, not {head}; someone else pushed this branch",
                run.html_url, run.head_sha
            ));
        }
        if run.status == "completed" {
            return Ok(run.conclusion.unwrap_or_default());
        }
        thread::sleep(POLL_EVERY);
    }
}

fn api<T: DeserializeOwned>(args: &[&str]) -> Result<T, String> {
    let output = run_checked(Command::new("gh").arg("api").args(args), API_TIMEOUT)
        .map_err(|error| error.to_string())?;
    let text = output.stdout_text();
    serde_json::from_str(&text).map_err(|error| format!("gh api wrote {text:.200}: {error}"))
}

fn step(program: &str, args: &[&str]) -> Result<(), String> {
    let command = format!("{program} {}", args.join(" "));
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|error| format!("{command}: {error}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("{command}: {status}"))
}

fn note(message: &str) {
    drop(writeln!(io::stderr(), "dx-ci: {message}"));
}
