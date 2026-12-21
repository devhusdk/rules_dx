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
        let parsed: Value =
            serde_json::from_str(&dx_testing::read(&path)).expect("the lint env must be JSON");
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
                let run =
                    dx_testing::run(&binary, &[], &pairs).expect("the lint binary must start");
                Run {
                    code: run.status.code(),
                    host,
                    linted,
                    stderr: run.stderr,
                }
            })
            .collect()
    }

    #[derive(Debug, PartialEq, Eq)]
    struct Outcome {
        code: Option<i32>,
        host: String,
        linted_hosts: Vec<String>,
        verdicts: Vec<String>,
    }

    fn outcomes(runs: &[Run]) -> Vec<Outcome> {
        runs.iter()
            .map(|run| Outcome {
                code: run.code,
                host: run.host.clone(),
                linted_hosts: run
                    .linted
                    .split(' ')
                    .filter_map(|entry| entry.split_once('='))
                    .filter(|(_, files)| !files.is_empty())
                    .map(|(host, _)| host.to_owned())
                    .collect(),
                verdicts: run
                    .stderr
                    .lines()
                    .filter_map(|line| line.strip_prefix("clippy_findings: "))
                    .map(str::to_owned)
                    .collect(),
            })
            .collect()
    }

    fn outcome(host: &str, code: i32, verdict: &str) -> Outcome {
        Outcome {
            code: Some(code),
            host: host.to_owned(),
            linted_hosts: vec![host.to_owned()],
            verdicts: vec![format!("{host}: {verdict}")],
        }
    }

    fn clean(hosts: &[&str]) -> Vec<Outcome> {
        hosts
            .iter()
            .map(|host| outcome(host, 0, "no findings"))
            .collect()
    }

    const EVERY_HOST: [&str; 6] = [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "macos_x86_64",
        "windows_arm64",
        "windows_x86_64",
    ];

    #[test]
    fn host_gated_findings_fail_for_their_host_and_name_it() {
        assert_eq!(
            outcomes(&runs("DX_HOST_GATED_ENVS", "lint_host_gated")),
            [
                outcome("linux_arm64", 0, "no findings"),
                outcome("linux_x86_64", 0, "no findings"),
                outcome("macos_arm64", 1, "clippy::needless_return: 1 finding(s)"),
                outcome("macos_x86_64", 1, "clippy::needless_return: 1 finding(s)"),
                outcome("windows_arm64", 1, "clippy::len_zero: 1 finding(s)"),
                outcome("windows_x86_64", 1, "clippy::len_zero: 1 finding(s)"),
            ]
        );
    }

    #[test]
    fn a_target_incompatible_with_one_host_is_still_linted_for_the_others() {
        assert_eq!(
            outcomes(&runs("DX_NOT_WINDOWS_ENVS", "lint_not_windows")),
            clean(&["linux_arm64", "linux_x86_64", "macos_arm64", "macos_x86_64"])
        );
    }

    #[test]
    fn runtime_inputs_a_lint_host_cannot_analyze_leave_every_host_linted() {
        assert_eq!(
            outcomes(&runs("DX_RUNTIME_INPUTS_ENVS", "lint_runtime_inputs")),
            clean(&EVERY_HOST)
        );
    }

    #[test]
    fn cc_rs_build_scripts_run_for_every_host_so_each_host_is_linted() {
        assert_eq!(
            outcomes(&runs("DX_CC_RS_ENVS", "lint_cc_rs")),
            clean(&EVERY_HOST)
        );
    }
}
