#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::process::Command;

    const GH: &str = "case \"$2\" in\n  list) echo \"$OPEN_ISSUE\" ;;\n  *) printf '%s\\n' \"$@\" > \"$GH_CALLS\" ;;\nesac\n";

    fn update(open_issue: &str, passed: &str) -> (Option<i32>, Vec<String>) {
        let scratch = dx_test_scratch::tempdir("failure-issue");
        let work = scratch.path();
        dx_testing::shell_script(&work.join("bin/gh"), GH);
        let calls = work.join("calls");
        dx_test_scratch::write(work, "calls", "").expect("calls");
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_FAILURE_ISSUE_SH"))
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", work.join("bin").display()),
            )
            .env("GH_CALLS", &calls)
            .env("OPEN_ISSUE", open_issue)
            .env("GITHUB_REPOSITORY", "owner/repo")
            .env("GITHUB_RUN_ID", "42")
            .env("GITHUB_SERVER_URL", "https://github.example")
            .env("GITHUB_SHA", "abc123")
            .env("PASSED", passed)
            .env("TITLE", "main broke")
            .run_output()
            .expect("run update.sh");
        let recorded = dx_testing::read(&calls)
            .lines()
            .map(str::to_owned)
            .collect();
        (done.status.code(), recorded)
    }

    #[test]
    fn a_failure_opens_or_updates_the_issue_and_a_pass_closes_it() {
        let run = "abc123 in https://github.example/owner/repo/actions/runs/42";
        let failed = format!("Failed at {run}");
        let failed_again = format!("Failed again at {run}");
        let passed = format!("Passed at {run}");
        let cases: [(&str, &str, &[&str]); 4] = [
            (
                "",
                "false",
                &[
                    "issue",
                    "create",
                    "--title",
                    "main broke",
                    "--body",
                    &failed,
                ],
            ),
            (
                "7",
                "false",
                &["issue", "comment", "7", "--body", &failed_again],
            ),
            ("7", "true", &["issue", "close", "7", "--comment", &passed]),
            ("", "true", &[]),
        ];
        for (open_issue, result, expected) in cases {
            let (code, calls) = update(open_issue, result);
            assert_eq!(code, Some(0i32), "{open_issue:?} {result}");
            assert_eq!(calls, expected, "{open_issue:?} {result}");
        }
    }

    #[test]
    fn a_result_that_is_neither_true_nor_false_changes_no_issue() {
        let (code, calls) = update("7", "skipped");
        assert_eq!(code, Some(2i32));
        assert_eq!(calls, Vec::<String>::new());
    }
}
