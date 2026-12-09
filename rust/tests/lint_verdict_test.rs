#[cfg(test)]
mod tests {
    use std::env;

    struct Case {
        code: i32,
        diagnostics: &'static str,
        lint: &'static str,
        name: &'static str,
        stderr: &'static [&'static str],
    }

    const CASES: &[Case] = &[
        Case {
            name: "a dirty target fails and counts each lint",
            lint: "DX_DIRTY_LINT",
            diagnostics: "DX_DIRTY_DIAGNOSTICS",
            code: 1,
            stderr: &[
                "lint_dirty.rs:5:",
                "clippy_findings: linux_x86_64: clippy::len_zero: 1 finding(s)",
            ],
        },
        Case {
            name: "a clean target passes",
            lint: "DX_CLEAN_LINT",
            diagnostics: "DX_CLEAN_DIAGNOSTICS",
            code: 0,
            stderr: &["clippy_findings: linux_x86_64: no findings"],
        },
    ];

    #[test]
    fn every_finding_fails_the_lint() {
        for case in CASES {
            let key = env::var(case.lint).expect("the lint binary env must be set");
            let binary =
                dx_testing::rlocation(&key).expect("the lint binary must resolve from runfiles");
            let files = env::var(case.diagnostics)
                .expect("the diagnostics env must be set")
                .replace(' ', ",");
            let linted = format!("linux_x86_64={files}");
            let run = dx_testing::run(&binary, &[], &[("DX_CLIPPY_LINTED", linted.as_str())])
                .expect("the lint binary must start");
            let stderr = &run.stderr;
            assert_eq!(
                run.status.code(),
                Some(case.code),
                "{}\nstderr:\n{stderr}",
                case.name
            );
            for expected in case.stderr {
                assert!(
                    stderr.contains(expected),
                    "{} lacks {expected:?}\nstderr:\n{stderr}",
                    case.name
                );
            }
        }
    }
}
