use crate::command::command_head;
use crate::heap::{HISTOGRAM_WAIT, HeapWatch};
use crate::shared;
use core::fmt::Write as _;
use core::time::Duration;
use dx_path::host::Os;
#[cfg(unix)]
use dx_process_core::lifecycle::Exit;
use dx_testing::Run;
use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
#[cfg(windows)]
use std::process;
use std::process::Command;
#[cfg(unix)]
use std::process::ExitStatus;
use std::time::Instant;

pub(crate) const fn call_deadline_floor(os: Os) -> Duration {
    Duration::from_secs(match os {
        Os::Windows => 1500,
        _ => 300,
    })
}

const CALL_DEADLINE_MARGIN: Duration = Duration::from_secs(30);

const ABRUPT_EXIT: &str = "Server terminated abruptly (";

const LOG_FILE: &str = "log file: '";

pub(crate) const SERVER_LOG_LINES: usize = 100;

pub(crate) fn call_deadline(os: Os, test_timeout: Option<&str>) -> Duration {
    let floor = call_deadline_floor(os);
    test_timeout
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(|secs| Duration::from_secs(secs).saturating_sub(CALL_DEADLINE_MARGIN))
        .map_or(floor, |limit| limit.max(floor))
}

pub(crate) fn output_within(
    command: &mut Command,
    limit: Duration,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<Run, String> {
    use dx_process_core::lifecycle::{
        CapturePolicy, ChildOutcome, CleanupBudget, Descendants, run_command_until,
    };
    let outcome = run_command_until(
        command,
        &CapturePolicy::new(usize::MAX),
        limit,
        Descendants::Detachable,
        CleanupBudget::STANDARD,
        stop,
    )
    .map_err(|error| format!("{command:?} did not start: {error}"))?;
    match outcome {
        ChildOutcome::Finished {
            exit,
            stdout,
            stderr,
        } => Ok(Run {
            status: exit_status(exit),
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        }),
        ChildOutcome::TimedOut { stdout, stderr } => Err(format!(
            "{command:?} did not finish within {}s and was stopped after printing:\n{}{}",
            limit.as_secs(),
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        )),
        other => Err(format!("{command:?} ended with {other:?}")),
    }
}

#[cfg(unix)]
fn exit_status(exit: Exit) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt as _;
    match exit {
        Exit::Code(code) => ExitStatus::from_raw((code & 0xff) << 8i32),
        Exit::Signal(signal) => ExitStatus::from_raw(signal),
        _ => ExitStatus::from_raw(1i32 << 8i32),
    }
}

#[cfg(windows)]
fn exit_status(exit: dx_process_core::lifecycle::Exit) -> process::ExitStatus {
    use std::os::windows::process::ExitStatusExt as _;
    let code = exit.code().unwrap_or(1);
    process::ExitStatus::from_raw(code.cast_unsigned())
}

#[must_use]
#[track_caller]
#[inline]
pub fn capture(command: Command, what: &str) -> Run {
    watched(command, what, None)
}

#[track_caller]
pub(crate) fn watched(mut command: Command, what: &str, watch: Option<&HeapWatch>) -> Run {
    let limit = call_deadline(Os::host(), env::var("TEST_TIMEOUT").ok().as_deref());
    let head = command_head(&command);
    let started = Instant::now();
    let poll = || {
        for report in watch.map(HeapWatch::poll).unwrap_or_default() {
            shared::warn(&report);
        }
        None
    };
    let run = output_within(&mut command, limit, &poll).map(|mut done| {
        let logs = server_logs(&done.combined());
        done.stderr.push_str(&logs);
        done
    });
    shared::warn(&format!(
        "nested {what}: {:.1}s: {head}",
        started.elapsed().as_secs_f64()
    ));
    if let Ok(done) = &run
        && let Some(summary) = process_summary(&done.combined())
    {
        shared::warn(&format!("nested {what}: {summary}"));
    }
    let failed = !run.as_ref().is_ok_and(|done| done.status.success());
    for report in watch
        .map(|heap| heap.finish(failed, HISTOGRAM_WAIT))
        .unwrap_or_default()
    {
        shared::warn(&report);
    }
    let done = run.unwrap_or_else(|error| panic!("run {what}: {error}"));
    let stale = stale_options(&done.stderr);
    assert!(
        stale.is_empty(),
        "nested {what} passed options Bazel calls deprecated or no-op; drop or rename them:\n{}",
        stale.join("\n")
    );
    done
}

fn stale_options(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter(|line| {
            (line.contains("Option '") && line.contains("' is deprecated"))
                || (line.contains("Flag --no") && line.contains(" is deprecated. Use --"))
        })
        .collect()
}

#[must_use]
fn process_summary(output: &str) -> Option<&str> {
    output
        .lines()
        .rev()
        .find(|line| line.starts_with("INFO: ") && line.contains(" processes: "))
}

fn crashed_servers(output: &str) -> Vec<PathBuf> {
    let mut logs = Vec::new();
    for line in output.lines() {
        let jvm_out = line
            .split_once(ABRUPT_EXIT)
            .and_then(|(_, rest)| rest.split_once(LOG_FILE))
            .and_then(|(_, rest)| rest.split_once('\''))
            .map(|(path, _)| PathBuf::from(path));
        if let Some(path) = jvm_out
            && !logs.contains(&path)
        {
            logs.push(path);
        }
    }
    logs
}

fn tail(path: &Path) -> String {
    match fs::read(path) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.lines().collect();
            let start = lines.len().saturating_sub(SERVER_LOG_LINES);
            lines.get(start..).unwrap_or_default().join("\n")
        }
        Err(error) => format!("cannot read {}: {error}", path.display()),
    }
}

fn server_logs(output: &str) -> String {
    crashed_servers(output)
        .into_iter()
        .flat_map(|jvm_out| {
            let java_log = jvm_out
                .parent()
                .and_then(Path::parent)
                .map(|base| base.join("java.log"));
            core::iter::once(jvm_out).chain(java_log)
        })
        .fold(String::new(), |mut report, log| {
            writeln!(
                report,
                "\n--- {} (last {SERVER_LOG_LINES} lines) ---\n{}",
                log.display(),
                tail(&log)
            )
            .unwrap_or_default();
            report
        })
}
