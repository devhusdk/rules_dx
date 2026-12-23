#[cfg(test)]
mod tests {
    use std::env;

    use serde_json::Value;

    const ENV_SUFFIX: &str = ".clippy_env.json";

    #[derive(Debug, PartialEq, Eq)]
    struct Outcome {
        code: Option<i32>,
        linted_hosts: Vec<String>,
        verdicts: Vec<String>,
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

    fn run(fixture: &str) -> Outcome {
        let key = env::var(fixture).expect("the fixture env must be set");
        let binary = key
            .strip_suffix(ENV_SUFFIX)
            .and_then(|name| dx_testing::rlocation(name).ok())
            .expect("the lint binary must resolve beside its env file");
        let envs = lint_env(&key);
        let pairs: Vec<(&str, &str)> = envs
            .iter()
            .map(|pair| (pair.0.as_str(), pair.1.as_str()))
            .collect();
        let linted_hosts = pairs
            .iter()
            .filter(|pair| pair.0 == "DX_CLIPPY_LINTED")
            .flat_map(|pair| pair.1.split(' '))
            .filter_map(|entry| entry.split_once('='))
            .filter(|(_, files)| !files.is_empty())
            .map(|(host, _)| host.to_owned())
            .collect();
        let run = dx_testing::run(&binary, &[], &pairs).expect("the lint binary must start");
        Outcome {
            code: run.status.code(),
            linted_hosts,
            verdicts: run
                .stderr
                .lines()
                .filter_map(|line| line.strip_prefix("clippy_findings: "))
                .map(str::to_owned)
                .collect(),
        }
    }

    fn outcome(code: i32, linted_hosts: &[&str], verdicts: &[&str]) -> Outcome {
        Outcome {
            code: Some(code),
            linted_hosts: linted_hosts.iter().map(|&host| host.to_owned()).collect(),
            verdicts: verdicts.iter().map(|&verdict| verdict.to_owned()).collect(),
        }
    }

    const EVERY_HOST: [&str; 6] = [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "macos_x86_64",
        "windows_arm64",
        "windows_x86_64",
    ];

    const EVERY_HOST_CLEAN: [&str; 6] = [
        "linux_arm64: no findings",
        "linux_x86_64: no findings",
        "macos_arm64: no findings",
        "macos_x86_64: no findings",
        "windows_arm64: no findings",
        "windows_x86_64: no findings",
    ];

    #[test]
    fn a_finding_on_one_host_fails_and_names_that_host() {
        assert_eq!(
            run("DX_ONE_HOST_ENV"),
            outcome(
                1,
                &EVERY_HOST,
                &[
                    "linux_arm64: clippy::len_zero: 1 finding(s)",
                    "linux_x86_64: no findings",
                    "macos_arm64: no findings",
                    "macos_x86_64: no findings",
                    "windows_arm64: no findings",
                    "windows_x86_64: no findings",
                ]
            )
        );
    }

    #[test]
    fn findings_on_several_hosts_each_name_their_host() {
        assert_eq!(
            run("DX_HOST_GATED_ENV"),
            outcome(
                1,
                &EVERY_HOST,
                &[
                    "linux_arm64: no findings",
                    "linux_x86_64: no findings",
                    "macos_arm64: clippy::needless_return: 1 finding(s)",
                    "macos_x86_64: clippy::needless_return: 1 finding(s)",
                    "windows_arm64: clippy::len_zero: 1 finding(s)",
                    "windows_x86_64: clippy::len_zero: 1 finding(s)",
                ]
            )
        );
    }

    #[test]
    fn a_target_incompatible_with_one_host_is_still_linted_for_the_others() {
        assert_eq!(
            run("DX_NOT_WINDOWS_ENV"),
            outcome(
                0,
                &["linux_arm64", "linux_x86_64", "macos_arm64", "macos_x86_64"],
                &[
                    "windows_arm64: not linted, the target is incompatible with this host",
                    "windows_x86_64: not linted, the target is incompatible with this host",
                    "linux_arm64: no findings",
                    "linux_x86_64: no findings",
                    "macos_arm64: no findings",
                    "macos_x86_64: no findings",
                ]
            )
        );
    }

    #[test]
    fn runtime_inputs_a_lint_host_cannot_analyze_leave_every_host_linted() {
        assert_eq!(
            run("DX_RUNTIME_INPUTS_ENV"),
            outcome(0, &EVERY_HOST, &EVERY_HOST_CLEAN)
        );
    }

    #[test]
    fn cc_rs_build_scripts_run_for_every_host_so_each_host_is_linted() {
        assert_eq!(
            run("DX_CC_RS_ENV"),
            outcome(0, &EVERY_HOST, &EVERY_HOST_CLEAN)
        );
    }
}
