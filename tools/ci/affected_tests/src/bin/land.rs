use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::{self, Command, ExitCode};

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
    loop {
        fetch_main()?;
        let _merged = affected_tests::git(&["merge", "--no-edit", "origin/main"])?;
        test(&extra)?;
        step("bazel", &["run", "//cli/cli:dx", "--", "generate"])?;
        let _pushed = affected_tests::git(&["push", "origin", "HEAD"])?;
        fetch_main()?;
        if affected_tests::git(&["merge-base", "--is-ancestor", "origin/main", "HEAD"]).is_ok() {
            break;
        }
        note("main moved while its merge was tested; testing the new merge");
    }
    let head = affected_tests::git(&["rev-parse", "HEAD"])?;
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
            &format!("sha={}", head.trim()),
        ],
    )
}

fn fetch_main() -> Result<(), String> {
    affected_tests::git(&["fetch", "--no-tags", "origin", "main"]).map(drop)
}

fn test(extra: &[String]) -> Result<(), String> {
    let (affected, _changed) = affected_tests::since("origin/main")?;
    if extra.is_empty() && !affected.unfollowed.is_empty() {
        return Err(format!(
            "no target shows what these affect, so pass the tests of their language or folder: {}",
            affected.unfollowed.join(" ")
        ));
    }
    let patterns: Vec<&str> = affected
        .tests
        .iter()
        .chain(extra)
        .map(String::as_str)
        .collect();
    if patterns.is_empty() {
        return Ok(());
    }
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
