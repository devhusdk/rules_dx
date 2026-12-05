//! The lint verdict test crate.
#[cfg(test)]
mod tests {
    use std::env;

    struct Case {
        lint: &'static str,
        diagnostics: &'static str,
        debt: &'static str,
        code: i32,
        stderr: &'static [&'static str],
    }

    const CASES: &[Case] = &[
        Case {
            lint: "DX_DIRTY_LINT",
            diagnostics: "DX_DIRTY_DIAGNOSTICS",
            debt: "0",
            code: 1,
            stderr: &["lint_dirty.rs:5:", "clippy::len_zero", " finding(s)"],
        },
        Case {
            lint: "DX_DIRTY_LINT",
            diagnostics: "DX_DIRTY_DIAGNOSTICS",
            debt: "1",
            code: 0,
            stderr: &[
                "clippy::len_zero",
                "allowed by rust/private/quality/clippy_debt.bzl",
            ],
        },
        Case {
            lint: "DX_CLEAN_LINT",
            diagnostics: "DX_CLEAN_DIAGNOSTICS",
            debt: "0",
            code: 0,
            stderr: &["no findings"],
        },
        Case {
            lint: "DX_CLEAN_LINT",
            diagnostics: "DX_CLEAN_DIAGNOSTICS",
            debt: "1",
            code: 1,
            stderr: &["remove this target from rust/private/quality/clippy_debt.bzl"],
        },
    ];

    #[test]
    fn the_debt_list_only_tolerates_targets_with_findings() {
        for case in CASES {
            let key = env::var(case.lint).expect("the lint binary env must be set");
            let diagnostics = env::var(case.diagnostics).expect("the diagnostics env must be set");
            let binary =
                dx_testing::rlocation(&key).expect("the lint binary must resolve from runfiles");
            let run = dx_testing::run(
                &binary,
                &[],
                &[
                    ("DX_CLIPPY_DIAGNOSTICS", &diagnostics),
                    ("DX_CLIPPY_DEBT", case.debt),
                ],
            )
            .expect("the lint binary must start");
            let stderr = &run.stderr;
            assert_eq!(
                run.status.code(),
                Some(case.code),
                "{} debt={}\nstderr:\n{stderr}",
                case.lint,
                case.debt
            );
            for expected in case.stderr {
                assert!(
                    stderr.contains(expected),
                    "{} debt={} lacks {expected:?}\nstderr:\n{stderr}",
                    case.lint,
                    case.debt
                );
            }
        }
    }
}
