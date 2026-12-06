//! The lint verdict test crate.
#[cfg(test)]
mod tests {
    use std::env;
    use std::path::Path;

    const DIRTY: &str = "rust/tests/conformance:lint_dirty";

    const UPDATE_TARGET: &str = "//rust/tests/conformance:lint_dirty_lint_test";

    const UPDATE: &str = "tools/dx run //rust/tests/conformance:lint_dirty_lint_test -- --update";

    const DEBT_FILE: &str = "rust/private/quality/clippy_debt.bzl";

    const OTHER_DIRTY_LINTS: &[&str] = &[
        "clippy::missing_const_for_fn",
        "clippy::missing_inline_in_public_items",
        "clippy::must_use_candidate",
    ];

    struct Case {
        name: &'static str,
        dirty: bool,
        times: usize,
        host: &'static str,
        debt: &'static str,
        code: i32,
        stderr: &'static [&'static str],
    }

    const CASES: &[Case] = &[
        Case {
            name: "an unlisted dirty target fails",
            dirty: true,
            times: 1,
            host: "linux_x86_64",
            debt: "",
            code: 1,
            stderr: &[
                "lint_dirty.rs:5:",
                "clippy::len_zero: 1 finding(s), 0 allowed",
            ],
        },
        Case {
            name: "a listed count passes",
            dirty: true,
            times: 1,
            host: "linux_x86_64",
            debt: "linux_x86_64/clippy::len_zero=1",
            code: 0,
            stderr: &["4 finding(s), allowed by rust/private/quality/clippy_debt.bzl"],
        },
        Case {
            name: "a new lint on a listed target fails",
            dirty: true,
            times: 1,
            host: "macos_arm64",
            debt: "linux_x86_64/clippy::unwrap_used=2",
            code: 1,
            stderr: &[
                "clippy::len_zero: 1 finding(s), 0 allowed",
                "findings only macos_arm64 sees can be recorded with `tools/dx run //rust/tests/conformance:lint_dirty_lint_test -- --update`",
            ],
        },
        Case {
            name: "a higher count fails",
            dirty: true,
            times: 2,
            host: "linux_x86_64",
            debt: "linux_x86_64/clippy::len_zero=1",
            code: 1,
            stderr: &["clippy::len_zero: 2 finding(s), 1 allowed"],
        },
        Case {
            name: "a higher count fails off the canonical host",
            dirty: true,
            times: 2,
            host: "windows_x86_64",
            debt: "linux_x86_64/clippy::len_zero=1",
            code: 1,
            stderr: &["clippy::len_zero: 2 finding(s), 1 allowed"],
        },
        Case {
            name: "a lower count fails on the canonical host",
            dirty: true,
            times: 1,
            host: "linux_x86_64",
            debt: "linux_x86_64/clippy::len_zero=2",
            code: 1,
            stderr: &["clippy::len_zero: 1 finding(s), 2 listed", UPDATE],
        },
        Case {
            name: "a lower count passes off the canonical host",
            dirty: true,
            times: 1,
            host: "windows_x86_64",
            debt: "linux_x86_64/clippy::len_zero=2",
            code: 0,
            stderr: &["allowed by"],
        },
        Case {
            name: "host findings add to the canonical count",
            dirty: true,
            times: 2,
            host: "windows_x86_64",
            debt: "linux_x86_64/clippy::len_zero=1 windows_x86_64/clippy::len_zero=1",
            code: 0,
            stderr: &["8 finding(s), allowed by"],
        },
        Case {
            name: "host findings do not apply on the canonical host",
            dirty: true,
            times: 2,
            host: "linux_x86_64",
            debt: "linux_x86_64/clippy::len_zero=1 windows_x86_64/clippy::len_zero=1",
            code: 1,
            stderr: &["clippy::len_zero: 2 finding(s), 1 allowed"],
        },
        Case {
            name: "a lower count fails against the host's own extra",
            dirty: true,
            times: 1,
            host: "windows_x86_64",
            debt: "linux_x86_64/clippy::len_zero=1 windows_x86_64/clippy::len_zero=1",
            code: 1,
            stderr: &[
                "clippy::len_zero: 1 finding(s), 2 listed",
                "tools/dx run //rust/tests/conformance:lint_dirty_lint_test -- --update",
            ],
        },
        Case {
            name: "an unlisted clean target passes",
            dirty: false,
            times: 1,
            host: "linux_x86_64",
            debt: "",
            code: 0,
            stderr: &["no findings"],
        },
        Case {
            name: "a listed clean target fails on the canonical host",
            dirty: false,
            times: 1,
            host: "linux_x86_64",
            debt: "linux_x86_64/clippy::len_zero=1",
            code: 1,
            stderr: &["clippy::len_zero: 0 finding(s), 1 listed", UPDATE],
        },
    ];

    struct Lint {
        binary: std::path::PathBuf,
        diagnostics: String,
    }

    fn lint(dirty: bool) -> Lint {
        let (binary, diagnostics) = if dirty {
            ("DX_DIRTY_LINT", "DX_DIRTY_DIAGNOSTICS")
        } else {
            ("DX_CLEAN_LINT", "DX_CLEAN_DIAGNOSTICS")
        };
        let key = env::var(binary).expect("the lint binary env must be set");
        Lint {
            binary: dx_testing::rlocation(&key)
                .expect("the lint binary must resolve from runfiles"),
            diagnostics: env::var(diagnostics).expect("the diagnostics env must be set"),
        }
    }

    fn run(
        dirty: bool,
        times: usize,
        host: &str,
        debt: &str,
        args: &[&str],
        workspace: Option<&Path>,
    ) -> dx_testing::Run {
        let lint = lint(dirty);
        let files = lint.diagnostics.replace(' ', ",");
        let linted = format!("{host}/{DIRTY}={}", vec![files.as_str(); times].join(","));
        let mut debt = debt.to_owned();
        if dirty && !debt.is_empty() {
            for other in OTHER_DIRTY_LINTS {
                debt.push_str(&format!(" linux_x86_64/{other}={times}"));
            }
        }
        let workspace = workspace.map(dx_testing::path_text).unwrap_or_default();
        let mut envs = vec![
            ("DX_CLIPPY_LINTED", linted.as_str()),
            ("DX_CLIPPY_DEBT", debt.as_str()),
            ("DX_CLIPPY_UPDATE_TARGET", UPDATE_TARGET),
            ("DX_CLIPPY_CANONICAL_HOST", "linux_x86_64"),
        ];
        if !workspace.is_empty() {
            envs.push(("BUILD_WORKSPACE_DIRECTORY", workspace.as_str()));
        }
        dx_testing::run(&lint.binary, args, &envs).expect("the lint binary must start")
    }

    #[test]
    fn the_debt_is_a_per_lint_ratchet() {
        for case in CASES {
            let run = run(case.dirty, case.times, case.host, case.debt, &[], None);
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

    const OTHER: &str = "\"\"\"Clippy findings per lint that each rules_dx Rust target may keep: linux_x86_64 counts must match exactly, every other host may add the findings only it sees.\"\"\"\n\nCLIPPY_DEBT = {\n    \"linux_x86_64\": {\n        \"cli/a:a\": {\n            \"clippy::panic\": 1,\n        },\n        \"rust/tests/conformance:lint_dirty\": {\n            \"clippy::len_zero\": 3,\n        },\n    },\n}\n";

    #[test]
    fn update_records_the_canonical_counts_and_the_host_extras() {
        let workspace = dx_testing::scratch_dir("workspace");
        let file = workspace.join(DEBT_FILE);
        dx_testing::write(&file, OTHER);

        let canonical = run(true, 1, "linux_x86_64", "", &["--update"], Some(&workspace));
        assert_eq!(
            canonical.status.code(),
            Some(0i32),
            "stderr:\n{}",
            canonical.stderr
        );
        let text = dx_testing::read(&file);
        assert!(
            text.contains("        \"rust/tests/conformance:lint_dirty\": {\n            \"clippy::len_zero\": 1,\n            \"clippy::missing_const_for_fn\": 1,\n"),
            "{text}"
        );
        assert!(text.contains("\"cli/a:a\""), "{text}");

        let host = run(
            true,
            3,
            "windows_arm64",
            "",
            &["--update"],
            Some(&workspace),
        );
        assert_eq!(host.status.code(), Some(0i32), "stderr:\n{}", host.stderr);
        let text = dx_testing::read(&file);
        assert!(
            text.contains("    \"windows_arm64\": {\n        \"rust/tests/conformance:lint_dirty\": {\n            \"clippy::len_zero\": 2,\n            \"clippy::missing_const_for_fn\": 2,\n"),
            "{text}"
        );

        let clean = run(
            false,
            1,
            "linux_x86_64",
            "",
            &["--update"],
            Some(&workspace),
        );
        assert_eq!(clean.status.code(), Some(0i32), "stderr:\n{}", clean.stderr);
        let text = dx_testing::read(&file);
        assert!(
            text.ends_with("CLIPPY_DEBT = {\n    \"linux_x86_64\": {\n        \"cli/a:a\": {\n            \"clippy::panic\": 1,\n        },\n    },\n    \"windows_arm64\": {\n        \"rust/tests/conformance:lint_dirty\": {\n            \"clippy::len_zero\": 2,\n            \"clippy::missing_const_for_fn\": 2,\n            \"clippy::missing_inline_in_public_items\": 2,\n            \"clippy::must_use_candidate\": 2,\n        },\n    },\n}\n"),
            "{text}"
        );
    }

    #[test]
    fn a_batch_update_records_every_target_in_one_write() {
        let workspace = dx_testing::scratch_dir("batch");
        let file = workspace.join(DEBT_FILE);
        dx_testing::write(&file, OTHER);
        let lint = lint(true);
        let files = lint.diagnostics.replace(' ', ",");
        let batch = format!("linux_x86_64/cli/b:b={files} linux_x86_64/cli/c:c={files},{files}");
        let workspace_text = dx_testing::path_text(&workspace);
        let envs = [
            ("DX_CLIPPY_BATCH", batch.as_str()),
            ("DX_CLIPPY_CANONICAL_HOST", "linux_x86_64"),
            ("BUILD_WORKSPACE_DIRECTORY", workspace_text.as_str()),
        ];
        let run = dx_testing::run(&lint.binary, &["--update"], &envs)
            .expect("the lint binary must start");
        assert_eq!(run.status.code(), Some(0i32), "stderr:\n{}", run.stderr);
        let text = dx_testing::read(&file);
        assert!(
            text.contains("        \"cli/b:b\": {\n            \"clippy::len_zero\": 1,"),
            "{text}"
        );
        assert!(
            text.contains("        \"cli/c:c\": {\n            \"clippy::len_zero\": 2,"),
            "{text}"
        );
        assert!(text.contains("\"cli/a:a\""), "{text}");
    }
}
