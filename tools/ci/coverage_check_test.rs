#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::process::Command;

    fn report(minimum: &str, status: &str, covered: u32) -> String {
        format!(
            r#"{{"minimum":{minimum},"status":"{status}","covered_lines":{covered},"eligible_lines":4,"errors":[],"lines":{{"cli/a.rs":[1,1],"cli/sub/b.rs":[1,2],"go/c.go":[1,1],"go/empty.go":[0,0]}}}}"#
        )
    }

    #[test]
    fn only_a_report_that_meets_its_minimum_passes() {
        for (name, text, passes, says) in [
            (
                "met",
                Some(report("100", "pass", 4)),
                true,
                "100% (4/4 lines)",
            ),
            (
                "missed",
                Some(report("100", "fail", 3)),
                false,
                "75% (3/4 lines)",
            ),
            (
                "per directory",
                Some(report("100", "pass", 4)),
                true,
                "| `cli` | 66.66% (2/3 lines) |",
            ),
            (
                "no minimum",
                Some(report("null", "pass", 4)),
                false,
                "cannot be used",
            ),
            (
                "zero minimum",
                Some(report("0", "pass", 4)),
                false,
                "cannot be used",
            ),
            (
                "no status",
                Some(report("100", "pass", 4).replace("status", "other")),
                false,
                "100% (4/4 lines)",
            ),
            (
                "no lines",
                Some(report("100", "pass", 0).replace(":4,", ":0,")),
                false,
                "cannot be used",
            ),
            (
                "another document",
                Some("{}".to_owned()),
                false,
                "cannot be used",
            ),
            (
                "cut off",
                Some("{\"minimum\":100,".to_owned()),
                false,
                "cannot be used",
            ),
            ("blank", Some("\n".to_owned()), false, "cannot be used"),
            ("empty", Some(String::new()), false, "no coverage report"),
            ("missing", None, false, "no coverage report"),
        ] {
            let dir = dx_test_scratch::tempdir("coverage-check");
            let path = dir.path().join("sources.json");
            if let Some(text) = text {
                fs::write(&path, text).expect("write the report");
            }
            let done = Command::new("bash")
                .arg(dx_testing::env_file("DX_COVERAGE_CHECK_SCRIPT"))
                .arg(&path)
                .env_clear()
                .env("PATH", env::var_os("PATH").unwrap_or_default())
                .run_output()
                .expect("run coverage_check.sh");
            let out = String::from_utf8_lossy(&done.stdout);
            assert_eq!(done.status.success(), passes, "{name}: {out}");
            assert!(out.contains(says), "{name}: {out}");
        }
    }
}
