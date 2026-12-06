//! The all-hosts lint test crate.
#[cfg(test)]
mod tests {
    use std::env;

    use serde_json::Value;

    const EXPECTED: &[(&str, &str)] = &[
        ("linux_", "no findings"),
        ("macos_", "clippy::needless_return: 1 finding(s), 0 allowed"),
        ("windows_", "clippy::len_zero: 1 finding(s), 0 allowed"),
    ];

    fn lint_env() -> Vec<(String, String)> {
        let key = env::var("DX_HOST_GATED_ENV").expect("DX_HOST_GATED_ENV must be set");
        let path = dx_testing::rlocation(&key).expect("the lint env must resolve from runfiles");
        let value: Value = serde_json::from_str(&dx_testing::read(&path))
            .expect("the lint env must be JSON");
        value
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

    fn linted_hosts(envs: &[(String, String)]) -> Vec<String> {
        envs.iter()
            .filter(|(name, _)| name == "DX_CLIPPY_LINTED")
            .flat_map(|(_, value)| value.split(' '))
            .filter_map(|entry| entry.split_once('/').map(|(host, _)| host.to_owned()))
            .collect()
    }

    #[test]
    fn host_gated_findings_fail_for_their_host_from_linux() {
        let envs = lint_env();
        let hosts = linted_hosts(&envs);
        for (prefix, _) in EXPECTED {
            assert!(
                hosts.iter().any(|host| host.starts_with(prefix)),
                "no {prefix}* host is linted: {hosts:?}"
            );
        }
        let key = env::var("DX_HOST_GATED_LINT").expect("DX_HOST_GATED_LINT must be set");
        let binary =
            dx_testing::rlocation(&key).expect("the lint binary must resolve from runfiles");
        let pairs: Vec<(&str, &str)> = envs
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let run = dx_testing::run(&binary, &[], &pairs).expect("the lint binary must start");
        let stderr = &run.stderr;
        assert_eq!(run.status.code(), Some(1), "stderr:\n{stderr}");
        for host in &hosts {
            let (_, expected) = EXPECTED
                .iter()
                .find(|(prefix, _)| host.starts_with(prefix))
                .expect("every linted host has an expectation");
            let verdict = format!("clippy_findings: {host}: {expected}");
            assert!(
                stderr.lines().any(|line| line.starts_with(&verdict)),
                "{host} lacks {expected:?}\nstderr:\n{stderr}"
            );
        }
    }
}
