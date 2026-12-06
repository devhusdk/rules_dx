//! The cross lint test crate.
#[cfg(test)]
mod tests {
    use std::env;

    use serde_json::Value;

    const ENV_SUFFIX: &str = ".clippy_env.json";

    struct Run {
        code: Option<i32>,
        host: String,
        linted: String,
        stderr: String,
    }

    fn lint_env(key: &str) -> Vec<(String, String)> {
        let path = dx_testing::rlocation(key).expect("the lint env must resolve from runfiles");
        let parsed: Value = serde_json::from_str(&dx_testing::read(&path))
            .expect("the lint env must be JSON");
        parsed
            .as_object()
            .expect("the lint env must be an object")
            .iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    value.as_str().expect("env values are strings").to_owned(),
                )
            })
            .collect()
    }

    fn runs(fixture: &str, name: &str) -> Vec<Run> {
        let keys = env::var(fixture).expect("the fixture env must be set");
        keys.split(' ')
            .map(|key| {
                let binary_key = key
                    .strip_suffix(ENV_SUFFIX)
                    .expect("the env file sits beside its binary");
                let host = binary_key
                    .rsplit_once(&format!("/{name}_"))
                    .map(|(_, host)| host.to_owned())
                    .expect("the binary is named after its host");
                let binary = dx_testing::rlocation(binary_key)
                    .expect("the lint binary must resolve from runfiles");
                let envs = lint_env(key);
                let linted = envs
                    .iter()
                    .find(|pair| pair.0 == "DX_CLIPPY_LINTED")
                    .map(|pair| pair.1.clone())
                    .unwrap_or_default();
                let pairs: Vec<(&str, &str)> = envs
                    .iter()
                    .map(|pair| (pair.0.as_str(), pair.1.as_str()))
                    .collect();
                let run = dx_testing::run(&binary, &[], &pairs).expect("the lint binary must start");
                Run {
                    code: run.status.code(),
                    host,
                    linted,
                    stderr: run.stderr,
                }
            })
            .collect()
    }

    fn hosts(runs: &[Run]) -> Vec<&str> {
        runs.iter().map(|run| run.host.as_str()).collect()
    }

    #[test]
    fn host_gated_findings_fail_for_their_host_with_a_hint_that_names_it() {
        let runs = runs("DX_HOST_GATED_ENVS", "lint_host_gated");
        assert_eq!(
            hosts(&runs),
            [
                "linux_arm64",
                "linux_x86_64",
                "macos_arm64",
                "macos_x86_64",
                "windows_arm64",
                "windows_x86_64"
            ]
        );
        for run in &runs {
            let host = &run.host;
            let stderr = &run.stderr;
            assert!(
                run.linted.starts_with(&format!("{host}/")),
                "{host} is not linted: {}",
                run.linted
            );
            if host.starts_with("linux_") {
                assert_eq!(run.code, Some(0i32), "stderr:\n{stderr}");
                assert!(
                    stderr.contains(&format!("clippy_findings: {host}: no findings")),
                    "stderr:\n{stderr}"
                );
                continue;
            }
            let lint = if host.starts_with("macos_") {
                "clippy::needless_return"
            } else {
                "clippy::len_zero"
            };
            assert_eq!(run.code, Some(1i32), "stderr:\n{stderr}");
            let expected = [
                format!("clippy_findings: {host}: {lint}: 1 finding(s), 0 allowed"),
                format!(
                    "clippy_findings: findings only {host} sees can be recorded on {host} with `tools/dx run //rust/tests/conformance:lint_host_gated_lint_test -- --update`, or from this host with `tools/dx run --bazel-option --config=clippy_all_hosts //rust/tests:lint_host_gated_{host} -- --update`"
                ),
            ];
            for line in expected {
                assert!(
                    stderr.lines().any(|found| found.starts_with(&line)),
                    "{host} lacks {line:?}\nstderr:\n{stderr}"
                );
            }
        }
    }

    #[test]
    fn a_target_incompatible_with_one_host_is_still_linted_for_the_others() {
        let runs = runs("DX_NOT_WINDOWS_ENVS", "lint_not_windows");
        assert_eq!(
            hosts(&runs),
            ["linux_arm64", "linux_x86_64", "macos_arm64", "macos_x86_64"]
        );
        for run in &runs {
            let host = &run.host;
            let stderr = &run.stderr;
            assert_eq!(run.code, Some(0i32), "stderr:\n{stderr}");
            assert!(
                stderr.contains(&format!("clippy_findings: {host}: no findings")),
                "stderr:\n{stderr}"
            );
        }
    }

    #[test]
    fn a_host_whose_cc_rs_build_scripts_cannot_run_here_is_left_to_its_own_ci() {
        let runs = runs("DX_CC_RS_ENVS", "lint_cc_rs");
        assert_eq!(hosts(&runs).len(), 6, "{:?}", hosts(&runs));
        for run in &runs {
            let host = &run.host;
            let stderr = &run.stderr;
            assert_eq!(run.code, Some(0i32), "stderr:\n{stderr}");
            let skip = format!(
                "clippy_findings: {host}: left to its own CI, as cc-rs cannot run for it from this host in "
            );
            if host.starts_with("linux_") {
                assert!(
                    run.linted.starts_with(&format!("{host}/cli/digest:dx_digest=")),
                    "{host} is not linted: {}",
                    run.linted
                );
                assert!(!stderr.contains(&skip), "stderr:\n{stderr}");
            } else {
                assert!(run.linted.is_empty(), "{host} is linted: {}", run.linted);
                let line = stderr
                    .lines()
                    .find(|line| line.starts_with(&skip))
                    .unwrap_or_default();
                assert!(
                    line.contains("blake3"),
                    "{host} is not left to its CI for blake3\nstderr:\n{stderr}"
                );
                assert!(
                    stderr.contains("clippy_findings: no host linted here"),
                    "stderr:\n{stderr}"
                );
            }
        }
    }
}
