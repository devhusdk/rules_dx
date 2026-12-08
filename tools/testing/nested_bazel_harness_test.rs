//! Nested bazel harness test.
use core::time::Duration;

use dx_nested as nested;
use dx_testing::{read_runfiles, resolve_runfiles, rlocation, run};
use std::env;
use std::fs;
use std::path;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_repo_env_refetches_the_probe() {
        let case = nested::case("refetch");
        case.write(
        "probe.bzl",
        r#"def _impl(rctx):
    value = rctx.os.environ.get("DX_REFETCH_PROBE")
    rctx.file("BUILD.bazel", "filegroup(name = \"all\", srcs = [], tags = [\"" + str(value) + "\"])\n")

probe = repository_rule(implementation = _impl, environ = ["DX_REFETCH_PROBE"])
"#,
    );
        case.write("BUILD.bazel", "");
        case.write(
        "MODULE.bazel",
        "module(name = \"refetch\")\n\nprobe = use_repo_rule(\"//:probe.bzl\", \"probe\")\nprobe(name = \"probe\")\n",
    );
        let query = |value: &str| {
            vec![
                "query".to_owned(),
                "--color=no".to_owned(),
                "--curses=no".to_owned(),
                format!("--repo_env=DX_REFETCH_PROBE={value}"),
                "@probe//:all".to_owned(),
            ]
        };
        let first = query("a");
        let first: Vec<&str> = first.iter().map(String::as_str).collect();
        let run = case.bazel(&first);
        assert!(run.status.success(), "{}", run.combined());
        let second = query("b");
        let second: Vec<&str> = second.iter().map(String::as_str).collect();
        let changed = case.refetched_after_restart(&second, "probe-2.log");
        assert!(
            changed.iter().any(|context| context.contains("probe")),
            "a changed repo env did not refetch the probe: {changed:?}"
        );
        case.assert_no_refetch(&second);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn nested_commands_see_no_host_path_and_a_home_under_the_test_tmpdir() {
        let tmpdir = PathBuf::from(env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"));
        let case = nested::case("environment");
        fs::write(
            case.join("MODULE.bazel"),
            "module(name = \"environment\")\n",
        )
        .unwrap_or_else(|error| panic!("write MODULE.bazel: {error}"));
        let run = case.bazel(&["info", "output_base"]);
        assert!(run.status.success(), "{}", run.combined());
        let output_base = PathBuf::from(run.stdout.trim());
        assert!(
            output_base.starts_with(case.user_root()),
            "{}",
            output_base.display()
        );
        assert!(
            case.root().starts_with(&tmpdir),
            "{}",
            case.root().display()
        );
        let environ = fs::read(format!("/proc/{}/environ", case.servers()[0])).expect("environ");
        let environ = String::from_utf8_lossy(&environ);
        let vars: Vec<&str> = environ.split('\0').collect();
        let bin = case.wrapper();
        let path = format!("PATH={}:/dx_no_path", bin.parent().expect("bin").display());
        assert!(vars.contains(&path.as_str()), "{vars:?}");
        let home = vars
            .iter()
            .find_map(|var| var.strip_prefix("HOME="))
            .expect("HOME");
        assert!(Path::new(home).starts_with(&tmpdir), "{home}");
    }

    #[test]
    fn nested_bazel_runs_the_pinned_binary_without_bazelisk() {
        let key = env::var(nested::PINNED_ENV)
            .unwrap_or_else(|_| panic!("{} must name the pinned binary", nested::PINNED_ENV));
        let pinned =
            path::absolute(rlocation(&key).expect("pinned runfile")).expect("absolute pinned path");
        let config = nested::Config::from_env().unwrap_or_else(|error| panic!("config: {error}"));
        assert_eq!(config.bazel, pinned);
        assert!(config.bazel.is_absolute(), "{}", config.bazel.display());
        let case = nested::case("pinned");
        fs::write(case.join("MODULE.bazel"), "module(name = \"pinned\")\n")
            .unwrap_or_else(|error| panic!("write MODULE.bazel: {error}"));
        let run = case.bazel(&["version"]);
        assert!(run.status.success(), "{}", run.combined());
        let own = dx_testing::run(&pinned, &["--version"], &[])
            .unwrap_or_else(|error| panic!("pinned --version: {error}"));
        assert!(own.status.success(), "{}", own.stderr);
        let tag = own
            .stdout
            .split_whitespace()
            .last()
            .expect("pinned version token");
        let pinned_file = read_runfiles(".bazelversion");
        let pin = pinned_file.trim();
        assert_eq!(
            tag,
            pin.rsplit_once('/').map_or(pin, |(_, last)| last),
            "the pinned binary is not the .bazelversion build"
        );
        let expected = format!("Build label: {tag}");
        assert!(
            run.stdout.lines().any(|line| line.trim() == expected),
            "{}",
            run.combined()
        );
    }

    fn tmpdir() -> PathBuf {
        PathBuf::from(env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"))
    }

    fn probe(shared: &str) -> dx_testing::Run {
        let rel = env::var("DX_NESTED_PROBE")
            .unwrap_or_else(|_| panic!("DX_NESTED_PROBE must name the probe"));
        let version = read_runfiles(".bazelversion");
        let probe_tmp = dx_test_scratch::scratch("probe").unwrap().keep();
        let env = [
            ("TEST_TMPDIR", probe_tmp.to_string_lossy().into_owned()),
            (nested::SHARED_ENV, shared.to_owned()),
            (nested::SHARED_LIMIT_ENV, String::new()),
            ("DX_PROBE_BAZEL_VERSION", version.trim().to_owned()),
        ];
        let env: Vec<(&str, &str)> = env
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        let probe = run(&resolve_runfiles(&rel), &[], &env)
            .unwrap_or_else(|error| panic!("run probe: {error}"));
        assert!(probe.status.success(), "{}", probe.combined());
        probe
    }

    fn probe_line<'a>(probe: &'a dx_testing::Run, key: &str) -> &'a str {
        probe
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("probe printed no {key}: {}", probe.combined()))
    }

    #[test]
    fn a_shared_root_extracts_the_install_base_once_and_reuses_a_repository() {
        let shared = tmpdir().join("shared");
        let shared = shared.to_string_lossy();
        let first = probe(&shared);
        assert_eq!(
            probe_line(&first, "extracted"),
            "true",
            "{}",
            first.combined()
        );
        assert!(
            probe_line(&first, "fetched").contains("dx_probe"),
            "{}",
            first.combined()
        );
        let second = probe(&shared);
        assert_eq!(
            probe_line(&second, "extracted"),
            "false",
            "{}",
            second.combined()
        );
        assert_eq!(probe_line(&second, "fetched"), "", "{}", second.combined());
    }

    #[test]
    fn without_a_shared_root_a_test_extracts_fetches_and_stops_its_server() {
        let probe = probe("");
        assert_eq!(
            probe_line(&probe, "extracted"),
            "true",
            "{}",
            probe.combined()
        );
        assert!(
            probe_line(&probe, "fetched").contains("dx_probe"),
            "{}",
            probe.combined()
        );
        let pid: u32 = probe_line(&probe, "server_pid")
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("probe printed no server pid: {}", probe.combined()));
        if let Err(error) = dx_test_wait::pid_gone(pid, Duration::from_secs(3)) {
            panic!("nested Bazel server {pid} outlived its test binary: {error}");
        }
    }
}
