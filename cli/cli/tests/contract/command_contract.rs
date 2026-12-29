#[cfg(test)]
mod tests {
    use clap::ValueEnum as _;
    use dx_plan::args::Command;
    use serde_json::Value;
    use std::fs;
    use std::process::{Command as Process, Stdio};

    #[derive(Clone, Copy, Debug)]
    enum Place {
        Outside,
        NoBazel,
    }

    struct Case {
        name: &'static str,
        place: Place,
        args: &'static [&'static str],
        exits: &'static [i32],
    }

    const CASES: [Case; 3] = [
        Case {
            name: "unknown flag",
            place: Place::NoBazel,
            args: &["--no-such-flag"],
            exits: &[2],
        },
        Case {
            name: "outside a workspace",
            place: Place::Outside,
            args: &["--workspace=."],
            exits: &[1, 2],
        },
        Case {
            name: "without Bazel",
            place: Place::NoBazel,
            args: &[],
            exits: &[0, 1, 2, 36],
        },
    ];

    struct Run {
        code: i32,
        stdout: String,
        stderr: String,
    }

    fn run(command: Command, case: &Case, output: &str) -> Run {
        let scratch = dx_test_scratch::tempdir("dx-contract-");
        let workspace = scratch.path().join("work");
        let home = scratch.path().join("home");
        fs::create_dir_all(&workspace).expect("workspace");
        fs::create_dir_all(&home).expect("home");
        if matches!(case.place, Place::NoBazel) {
            dx_test_scratch::write(&workspace, "MODULE.bazel", "module(name = \"app\")\n")
                .expect("module");
        }
        let empty = home.join("bin");
        let mut process = Process::new(dx_testing::dx_binary());
        let finished = dx_testing::hermetic_env(&mut process, &home)
            .env("PATH", &empty)
            .env("GIT_CEILING_DIRECTORIES", scratch.path())
            .env("DX_RELEASE_BASE_URL", "http://127.0.0.1:9")
            .env_remove("CI")
            .arg(command.name())
            .args(case.args)
            .arg(output)
            .current_dir(&workspace)
            .stdin(Stdio::null())
            .output()
            .expect("dx runs");
        Run {
            code: finished.status.code().expect("dx exits"),
            stdout: String::from_utf8(finished.stdout).expect("utf-8 stdout"),
            stderr: String::from_utf8(finished.stderr).expect("utf-8 stderr"),
        }
    }

    struct Reported {
        code: String,
        message: String,
        next: String,
    }

    impl Reported {
        fn assert_told(&self, plain: &Run, at: &str) {
            let line = self.message.lines().next().unwrap_or_default();
            let line = line.strip_prefix("error: ").unwrap_or(line);
            if self.code == "invalid_arguments" {
                assert!(
                    plain.stderr.contains(line),
                    "{at}: {line}: {}",
                    plain.stderr
                );
            } else if !plain.stderr.contains(&format!("dx: {}: {line}", self.code)) {
                let commands: Vec<&str> = self.next.split('`').skip(1).step_by(2).collect();
                assert!(
                    !commands.is_empty(),
                    "{at}: {}: {}",
                    self.code,
                    plain.stderr
                );
                for command in commands {
                    assert!(
                        plain.stdout.contains(command) || plain.stderr.contains(command),
                        "{at}: {command}: {}{}",
                        plain.stdout,
                        plain.stderr
                    );
                }
            }
        }
    }

    fn events(run: &Run, at: &str) -> Vec<Value> {
        run.stdout
            .lines()
            .map(|line| {
                serde_json::from_str(line)
                    .unwrap_or_else(|error| panic!("{at}: {line}: {error}\n{}", run.stderr))
            })
            .collect()
    }

    fn text<'a>(event: &'a Value, field: &str) -> &'a str {
        event[field].as_str().unwrap_or_default()
    }

    fn check_stream(command: Command, run: &Run, at: &str) -> Vec<Reported> {
        let events = events(run, at);
        let kinds: Vec<&str> = events.iter().map(|event| text(event, "event")).collect();
        let first = events
            .first()
            .unwrap_or_else(|| panic!("{at}: no events\n{}", run.stderr));
        assert_eq!(text(first, "event"), "command_started", "{at}: {kinds:?}");
        assert_eq!(text(first, "command"), command.name(), "{at}");
        let last = &events[events.len() - 1];
        assert_eq!(text(last, "event"), "command_finished", "{at}: {kinds:?}");
        for kind in ["command_started", "command_finished"] {
            assert_eq!(
                kinds.iter().filter(|found| **found == kind).count(),
                1,
                "{at}: one {kind}: {kinds:?}"
            );
        }
        assert_eq!(last["exit_code"], run.code, "{at}");
        let status = if run.code == 0 { "ok" } else { "failed" };
        assert_eq!(text(last, "status"), status, "{at}");
        let mut errors = Vec::new();
        for event in &events {
            assert!(event["schema"]["major"].is_u64(), "{at}: {event}");
            if text(event, "event") != "error" {
                continue;
            }
            for field in ["code", "cause", "message", "explanation"] {
                assert!(!text(event, field).is_empty(), "{at}: no {field}: {event}");
            }
            let code = text(event, "code");
            if code == "invalid_arguments" {
                assert_eq!(run.code, 2, "{at}: {event}");
            } else {
                assert!(!text(event, "next").is_empty(), "{at}: no next: {event}");
            }
            errors.push(Reported {
                code: code.to_owned(),
                message: text(event, "message").to_owned(),
                next: text(event, "next").to_owned(),
            });
        }
        assert_eq!(errors.is_empty(), run.code == 0, "{at}: {kinds:?}");
        errors
    }

    #[test]
    fn every_command_reports_errors_the_same_way() {
        for &command in Command::value_variants() {
            for case in &CASES {
                let at = format!("dx {} ({})", command.name(), case.name);
                let json = run(command, case, "--output=json");
                assert!(case.exits.contains(&json.code), "{at}: exit {}", json.code);
                let errors = check_stream(command, &json, &at);
                if !command.supports_json() {
                    continue;
                }
                let plain = run(command, case, "--output=text");
                assert_eq!(plain.code, json.code, "{at}: {}", plain.stderr);
                for error in errors {
                    error.assert_told(&plain, &at);
                }
            }
        }
    }
}
