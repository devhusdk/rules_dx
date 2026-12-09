use alloc::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

use dx_bep::{OutputLocations, TestResultRecord};

const GROUP_LIMIT: usize = 20;

const TAIL_BYTES: usize = 16 * 1024;

const TAIL_LINES: usize = 80;

#[derive(Debug, PartialEq, Eq)]
struct Failure {
    log: PathBuf,
    title: String,
}

pub(crate) fn print(args: &[String]) -> Result<(), String> {
    const USAGE: &str = "usage: producers_bin --test-log-tails (--bep FILE)...";
    let (pairs, leftover) = args.as_chunks::<2>();
    if !leftover.is_empty() || pairs.is_empty() {
        return Err(USAGE.to_owned());
    }
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
        .unwrap_or_default();
    let mut failures = Vec::new();
    let mut without_log = 0usize;
    for pair in pairs {
        let [kind, location] = pair.each_ref();
        if kind != "--bep" {
            return Err(USAGE.to_owned());
        }
        let bep_path = Path::new(location);
        if !bep_path.exists() {
            continue;
        }
        match bep_failures(bep_path, &workspace) {
            Ok((found, missing)) => {
                failures.extend(found);
                without_log = without_log.saturating_add(missing);
            }
            Err(problem) => {
                let _ignored: io::Result<()> = writeln!(
                    io::stdout(),
                    "test-log-tails: skipped {}: {problem}",
                    bep_path.display()
                );
            }
        }
    }
    let mut out = io::stdout().lock();
    render(&mut out, &failures, without_log, &stop_token())
        .map_err(|err| format!("test-log-tails: writing stdout: {err}"))
}

fn bep_failures(path: &Path, workspace: &Path) -> Result<(Vec<Failure>, usize), String> {
    let file = File::open(path).map_err(|err| err.to_string())?;
    let events = dx_bep::collect_test_events(BufReader::new(file), || {
        Some(OutputLocations::new(workspace))
    })
    .map_err(|err| err.to_string())?;
    let mut last: BTreeMap<(&str, Option<&str>, u32, u32), &TestResultRecord> = BTreeMap::new();
    for result in &events.results {
        let key = (
            result.label.as_str(),
            result.configuration.as_deref(),
            result.run,
            result.shard,
        );
        let entry = last.entry(key).or_insert(result);
        if result.attempt > entry.attempt {
            *entry = result;
        }
    }
    let failing: Vec<&TestResultRecord> = last
        .into_values()
        .filter(|result| result.status.as_deref() != Some("PASSED"))
        .collect();
    let mut found = Vec::new();
    let mut without_log = 0usize;
    for result in &failing {
        let Some(log) = result.files.iter().find(|output| output.name == "test.log") else {
            without_log = without_log.saturating_add(1);
            continue;
        };
        let repeated = failing
            .iter()
            .filter(|other| other.label == result.label)
            .count()
            > 1;
        let status = result.status.as_deref().unwrap_or("NO_STATUS");
        let title = if repeated {
            format!(
                "{} {status} (run {}, shard {})",
                result.label, result.run, result.shard
            )
        } else {
            format!("{} {status}", result.label)
        };
        found.push(Failure {
            log: log.exec_path.clone(),
            title,
        });
    }
    Ok((found, without_log))
}

fn render<W: Write>(
    out: &mut W,
    failures: &[Failure],
    without_log: usize,
    token: &str,
) -> io::Result<()> {
    for failure in failures.iter().take(GROUP_LIMIT) {
        writeln!(out, "::group::{}", escape_data(&failure.title))?;
        let (source, tail) = tail_of(failure);
        writeln!(out, "{source}")?;
        if let Some(text) = tail {
            writeln!(out, "::stop-commands::{token}")?;
            writeln!(out, "{text}")?;
            writeln!(out, "::{token}::")?;
        }
        writeln!(out, "::endgroup::")?;
    }
    let rest = failures.get(GROUP_LIMIT..).unwrap_or_default();
    if !rest.is_empty() {
        writeln!(
            out,
            "{} more failing tests, logs not shown (the first {GROUP_LIMIT} are above):",
            rest.len()
        )?;
        for failure in rest {
            writeln!(out, "  {}", failure.title)?;
        }
    }
    if without_log > 0 {
        writeln!(
            out,
            "{without_log} failing tests left no test.log (failed to build or aborted)"
        )?;
    }
    Ok(())
}

fn tail_of(failure: &Failure) -> (String, Option<String>) {
    let log = &failure.log;
    fs::read(log).map_or_else(
        |err| (format!("cannot read {}: {err}", log.display()), None),
        |bytes| {
            dx_bep::log_tail(&bytes, TAIL_LINES, TAIL_BYTES).map_or_else(
                || (format!("{} is empty", log.display()), None),
                |tail| {
                    (
                        format!("last {} lines of {}:", tail.lines().count(), log.display()),
                        Some(tail),
                    )
                },
            )
        },
    )
}

fn escape_data(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn stop_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    format!("test-log-tails-{}-{nanos}", process::id())
}

#[cfg(test)]
mod tests {
    use super::{Failure, GROUP_LIMIT, bep_failures, print, render};
    use std::fs;
    use std::path::Path;

    fn result_event(label: &str, attempt: u32, status: &str, log: &Path) -> String {
        let uri = dx_path::uri(log).expect("uri");
        format!(
            r#"{{"id":{{"testResult":{{"label":"{label}","run":1,"shard":1,"attempt":{attempt}}}}},"testResult":{{"status":"{status}","testActionOutput":[{{"name":"test.log","uri":"{uri}"}}]}}}}"#
        )
    }

    fn rendered(failures: &[Failure], without_log: usize) -> String {
        let mut out = Vec::new();
        render(&mut out, failures, without_log, "TOKEN").expect("render");
        String::from_utf8(out).expect("utf8")
    }

    #[test]
    fn bep_keeps_the_last_attempt_of_each_failing_test() {
        let dir = dx_test_scratch::scratch("test_log_tails").expect("scratch");
        let log = dir.path().join("test.log");
        fs::write(&log, "boom\n").expect("log");
        let stream = [
            result_event("//a:flaky", 1, "FAILED", &log),
            result_event("//a:flaky", 2, "PASSED", &log),
            result_event("//a:broken", 1, "FAILED", &log),
            result_event("//a:broken", 2, "TIMEOUT", &log),
            result_event("//a:fine", 1, "PASSED", &log),
        ]
        .join("\n");
        let bep = dir.path().join("bep.bin");
        fs::write(
            &bep,
            dx_bep_testing::encode_stream(&stream).expect("encode"),
        )
        .expect("bep");
        let (found, without_log) = bep_failures(&bep, dir.path()).expect("read");
        assert_eq!(without_log, 0);
        assert_eq!(
            found,
            vec![Failure {
                log,
                title: "//a:broken TIMEOUT".to_owned(),
            }]
        );
    }

    #[test]
    fn unknown_flag_is_rejected_even_when_its_file_is_missing() {
        let args = ["--bes".to_owned(), "/no/such/bep.bin".to_owned()];
        assert_eq!(
            print(&args),
            Err("usage: producers_bin --test-log-tails (--bep FILE)...".to_owned())
        );
    }

    #[test]
    fn bep_counts_failures_without_a_log() {
        let dir = dx_test_scratch::scratch("test_log_tails").expect("scratch");
        let bep = dir.path().join("bep.bin");
        let event = r#"{"id":{"testResult":{"label":"//a:t","run":1,"shard":1,"attempt":1}},"testResult":{"status":"FAILED"}}"#;
        fs::write(&bep, dx_bep_testing::encode_stream(event).expect("encode")).expect("bep");
        let (found, without_log) = bep_failures(&bep, dir.path()).expect("read");
        assert_eq!(found, Vec::<Failure>::new());
        assert_eq!(without_log, 1);
    }

    #[test]
    fn render_groups_the_tail_and_fences_workflow_commands() {
        let dir = dx_test_scratch::scratch("test_log_tails").expect("scratch");
        let log = dir.path().join("test.log");
        let lines: Vec<String> = (1u32..=100u32).map(|n| format!("line {n}")).collect();
        fs::write(&log, format!("{}\n::endgroup::\n", lines.join("\n"))).expect("log");
        let text = rendered(
            &[Failure {
                log,
                title: "//a:t FAILED".to_owned(),
            }],
            0,
        );
        assert!(text.starts_with("::group:://a:t FAILED\nlast 80 lines of "));
        assert!(!text.contains("line 21\n"));
        assert!(text.contains("::stop-commands::TOKEN\nline 22\n"));
        assert!(text.ends_with("line 100\n::endgroup::\n::TOKEN::\n::endgroup::\n"));
    }

    #[test]
    fn render_names_an_unreadable_log_and_caps_the_groups() {
        let missing = Failure {
            log: "/no/such/test.log".into(),
            title: "//a:t FAILED".to_owned(),
        };
        let text = rendered(&[missing], 0);
        assert!(text.contains("cannot read /no/such/test.log: "), "{text}");
        assert!(!text.contains("::stop-commands::"), "{text}");

        let many: Vec<Failure> = (0..GROUP_LIMIT + 2)
            .map(|n| Failure {
                log: "/no/such/test.log".into(),
                title: format!("//a:t{n} FAILED"),
            })
            .collect();
        let capped = rendered(&many, 3);
        assert_eq!(capped.matches("::group::").count(), GROUP_LIMIT);
        assert!(capped.contains("2 more failing tests, logs not shown"));
        assert!(capped.contains(&format!("  //a:t{} FAILED\n", GROUP_LIMIT + 1)));
        assert!(
            capped.ends_with("3 failing tests left no test.log (failed to build or aborted)\n")
        );
    }
}
