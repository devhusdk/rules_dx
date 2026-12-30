#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::process::Command;

    struct Ran {
        ok: bool,
        output: String,
        requests: Vec<String>,
    }

    fn run(name: &str, event: &str, newest: &str, checks: &str, exit: &str) -> Ran {
        let scratch = dx_test_scratch::tempdir(name);
        let dir = scratch.path().to_path_buf();
        let gh = dir.join("gh");
        let _bytes = fs::copy(dx_testing::env_file("DX_STUB_TOOL"), &gh).expect("copy the stub");
        fs::write(dir.join("gh.api.0.stdout"), newest).expect("newest commit");
        fs::write(dir.join("gh.api.1.stdout"), checks).expect("finished checks");
        fs::write(dir.join("gh.exit"), exit).expect("exit code");
        let output = dir.join("output");
        fs::write(&output, "").expect("output file");
        let mut path = vec![dir.clone()];
        path.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_UNCHECKED_COMMIT_SCRIPT"))
            .env_clear()
            .env("PATH", env::join_paths(path).expect("join PATH"))
            .env("DX_FULL_CHECK", "full")
            .env("GITHUB_EVENT_NAME", event)
            .env("GITHUB_OUTPUT", &output)
            .env("GITHUB_REF_NAME", "main")
            .env("GITHUB_REPOSITORY", "owner/repo")
            .env("GITHUB_SHA", "tested")
            .run_output()
            .expect("run unchecked_commit.sh");
        Ran {
            ok: done.status.success(),
            output: fs::read_to_string(&output).expect("outputs"),
            requests: fs::read_to_string(dir.join("gh.args"))
                .unwrap_or_default()
                .lines()
                .filter(|line| line.starts_with("repos/"))
                .map(str::to_owned)
                .collect(),
        }
    }

    const NEWEST: &str = "repos/owner/repo/commits/main";
    const CHECKS: &str = "repos/owner/repo/commits/tested/check-runs";
    const NEWER_CHECKS: &str = "repos/owner/repo/commits/newer/check-runs";
    const DISPATCH: &str = "repos/owner/repo/actions/workflows/ci.yml/dispatches";

    #[test]
    fn a_scheduled_run_checks_a_commit_once() {
        let new = run("new", "schedule", "tested\n", "0\n", "0");
        assert_eq!(new.output, "run=true\n");
        assert_eq!(new.requests, [NEWEST, CHECKS]);
        let checked = run("checked", "schedule", "tested\n", "1\n", "0");
        assert_eq!(checked.output, "run=false\n");
        assert_eq!(checked.requests, [NEWEST, CHECKS]);
    }

    #[test]
    fn a_scheduled_run_that_waited_hands_over_to_a_run_of_the_newest_commit() {
        let late = run("late", "schedule", "newer\n", "0\n", "0");
        assert_eq!(late.output, "run=false\n");
        assert_eq!(late.requests, [NEWEST, NEWER_CHECKS, DISPATCH]);
        let checked = run("late-checked", "schedule", "newer\n", "1\n", "0");
        assert_eq!(checked.output, "run=false\n");
        assert_eq!(checked.requests, [NEWEST, NEWER_CHECKS]);
    }

    #[test]
    fn a_run_that_a_person_starts_checks_the_commit_again() {
        let ran = run("manual", "workflow_dispatch", "newer\n", "1\n", "0");
        assert_eq!(ran.output, "run=true\n");
        assert_eq!(ran.requests, Vec::<String>::new());
    }

    #[test]
    fn an_unreadable_history_fails_instead_of_choosing() {
        let ran = run("unreadable", "schedule", "", "", "1");
        assert!(!ran.ok);
        assert_eq!(ran.output, "");
    }
}
