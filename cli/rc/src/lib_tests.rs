use super::*;

use std::collections::HashMap;

const WS: &str = "/ws";

const HOME_RC: &str = "/home/u/.bazelrc";
const WS_RC: &str = "/ws/.bazelrc";

const EXTRA_RC: &str = "/rc/extra";
const PROBE_RC: &str = "build --probe=on://x\n";

struct Host {
    files: HashMap<PathBuf, String>,
    read_user_rc: bool,
}

impl Host {
    fn file(mut self, path: &str, text: &str) -> Self {
        drop(self.files.insert(PathBuf::from(path), text.to_owned()));
        self
    }

    fn hermetic(mut self) -> Self {
        self.read_user_rc = false;
        self
    }
    fn new() -> Self {
        Self {
            files: HashMap::new(),
            read_user_rc: true,
        }
    }

    fn probe(&self, flags: &[&str]) -> bool {
        self.probe_with(&[], &[("HOME", "/home/u")], flags)
    }

    fn probe_with(&self, startup: &[&str], env: &[(&str, &str)], flags: &[&str]) -> bool {
        let env_get = |name: &str| {
            env.iter()
                .find(|entry| entry.0 == name)
                .map(|entry| (*entry.1).to_owned())
        };
        let read = |path: &Path| self.files.get(path).cloned();
        let owned_startup: Vec<String> = startup.iter().map(|opt| (*opt).to_owned()).collect();
        let owned_flags: Vec<String> = flags.iter().map(|flag| (*flag).to_owned()).collect();
        let lines = load_rc(
            &env_get,
            Path::new(WS),
            &read,
            self.read_user_rc,
            &owned_startup,
        );
        let options = effective_options(&lines, "build", &owned_flags);
        last_value(&options, "--probe").is_some_and(|value| !value.is_empty())
    }
}

#[test]
fn an_enabled_config_sets_the_option() {
    let host = Host::new().file(
        HOME_RC,
        "build:probe --probe=on://x\nbuild --config=probe\n",
    );
    assert!(host.probe(&[]));
}

#[test]
fn a_config_that_is_never_enabled_does_nothing() {
    let host = Host::new().file(HOME_RC, "build:probe --probe=on://x\n");
    assert!(!host.probe(&[]));
}

#[test]
fn common_and_nested_configs_expand() {
    let common = Host::new().file(WS_RC, "common:x --probe=on://a\ncommon --config=x\n");
    assert!(common.probe(&[]));
    let nested = Host::new().file(
        WS_RC,
        "build:inner --probe=on://a\nbuild:outer --config=inner\nbuild --config outer\n",
    );
    assert!(nested.probe(&[]));
}

#[test]
fn a_config_cycle_ends() {
    let host = Host::new().file(
        WS_RC,
        "build:a --config=b\nbuild:b --config=a\nbuild:b --probe=on://a\nbuild --config=a\n",
    );
    assert!(host.probe(&[]));
}

#[test]
fn passed_flags_come_last() {
    let host = Host::new().file(WS_RC, "build:probe --probe=on://x\n");
    assert!(host.probe(&["--config=probe"]));
    assert!(!host.probe(&["--config=probe", "--probe="]));
    assert!(host.probe(&["--probe", "on://y"]));
}

#[test]
fn home_rc_overrides_workspace_rc() {
    let host = Host::new()
        .file(WS_RC, "build --probe=on://x\n")
        .file(HOME_RC, "build --probe=\n");
    assert!(!host.probe(&[]));
}

#[test]
fn build_lines_beat_common_lines() {
    let host = Host::new()
        .file(WS_RC, "build --probe=on://x\n")
        .file(HOME_RC, "common --probe=\n");
    assert!(host.probe(&[]));
}

#[test]
fn a_test_only_option_does_not_count() {
    let host = Host::new().file(WS_RC, "test --probe=on://x\n");
    assert!(!host.probe(&[]));
}

#[test]
fn platform_configs_expand_when_enabled() {
    let os = Os::host().as_str();
    let text = format!("common --enable_platform_specific_config\nbuild:{os} --probe=on://a\n");
    assert!(Host::new().file(WS_RC, &text).probe(&[]));
    let off = format!("build:{os} --probe=on://a\n");
    assert!(!Host::new().file(WS_RC, &off).probe(&[]));
}

#[test]
fn platform_config_accepts_every_bazel_boolean_spelling() {
    let os = Os::host().as_str();
    for on in ["True", "TRUE", "yes", "t", "y", "1"] {
        let text =
            format!("common --enable_platform_specific_config={on}\nbuild:{os} --probe=on://a\n");
        assert!(Host::new().file(WS_RC, &text).probe(&[]), "{on}");
    }
    for off in ["False", "NO", "n", "f", "0"] {
        let text = format!(
            "common --enable_platform_specific_config\ncommon --enable_platform_specific_config={off}\nbuild:{os} --probe=on://a\n"
        );
        assert!(!Host::new().file(WS_RC, &text).probe(&[]), "{off}");
    }
}

#[test]
fn imports_are_read_in_place() {
    let host = Host::new()
        .file(WS_RC, "import %workspace%/tools/probe.bazelrc\n")
        .file("/ws/tools/probe.bazelrc", "build --probe=on://a\n");
    assert!(host.probe(&[]));
    let later = Host::new()
        .file(
            WS_RC,
            "try-import %workspace%/tools/probe.bazelrc\nbuild --probe=\n",
        )
        .file("/ws/tools/probe.bazelrc", "build --probe=on://a\n");
    assert!(!later.probe(&[]));
}

#[test]
fn hermetic_runs_skip_the_home_rc() {
    let host = Host::new()
        .file(HOME_RC, "build --probe=on://x\n")
        .hermetic();
    assert!(!host.probe(&[]));
}

#[test]
fn split_and_quoted_tokens_parse() {
    let split = Host::new().file(WS_RC, "build --probe on://x\n");
    assert!(split.probe(&[]));
    let quoted = Host::new().file(WS_RC, "build \"--probe=on://x\"\n");
    assert!(quoted.probe(&[]));
    let comment = Host::new().file(WS_RC, "# build --probe=on://x\n");
    assert!(!comment.probe(&[]));
}

#[test]
fn a_bazelrc_env_file_sets_the_option() {
    let host = Host::new().file(EXTRA_RC, PROBE_RC);
    assert!(host.probe_with(&[], &[("HOME", "/home/u"), ("BAZELRC", EXTRA_RC)], &[]));
}

#[test]
fn a_comma_separated_bazelrc_env_is_read_in_order() {
    let host = Host::new().file("/rc/b", PROBE_RC);
    let env = [("BAZELRC", "/rc/a,/rc/b")];
    assert!(host.probe_with(&[], &env, &[]));
}

#[test]
fn a_bazelrc_startup_option_sets_the_option() {
    let host = Host::new().file(EXTRA_RC, PROBE_RC);
    assert!(host.probe_with(&["--bazelrc=/rc/extra"], &[], &[]));
    assert!(host.probe_with(&["--bazelrc", "/rc/extra"], &[], &[]));
}

#[test]
fn a_dev_null_bazelrc_ends_the_list() {
    let host = Host::new().file(EXTRA_RC, PROBE_RC);
    assert!(!host.probe_with(&["--bazelrc=/dev/null", "--bazelrc=/rc/extra"], &[], &[]));
}

#[test]
fn bazelrc_files_are_not_read_when_hermetic() {
    let host = Host::new().file(EXTRA_RC, PROBE_RC).hermetic();
    assert!(!host.probe_with(&["--bazelrc=/rc/extra"], &[("BAZELRC", EXTRA_RC)], &[]));
}

fn options(host: &Host, command: &str, flags: &[&str]) -> Vec<String> {
    let owned_flags: Vec<String> = flags.iter().map(|flag| (*flag).to_owned()).collect();
    let lines = load_rc(
        &|_| None,
        Path::new(WS),
        &|path| host.files.get(path).cloned(),
        host.read_user_rc,
        &[],
    );
    effective_options(&lines, command, &owned_flags)
}

#[test]
fn command_levels_follow_bazel_inheritance() {
    let host = Host::new().file(
        "/ws/.bazelrc",
        "common --a=1\nbuild --a=2\ntest --a=3\nrun --a=4\ncoverage --a=5\nmod --b=6\n",
    );
    let last = |command: &str| {
        let options = options(&host, command, &[]);
        last_value(&options, "--a").map(str::to_owned)
    };
    assert_eq!(last("build").as_deref(), Some("2"));
    assert_eq!(last("test").as_deref(), Some("3"));
    assert_eq!(last("coverage").as_deref(), Some("5"));
    assert_eq!(last("run").as_deref(), Some("4"));
    assert_eq!(options(&host, "mod", &[]), ["--a=1", "--b=6"]);
}

#[test]
fn configs_respect_command_levels() {
    let host = Host::new().file("/ws/.bazelrc", "test:x --a=t\nbuild:x --a=b\n");
    let flags = ["--config=x"];
    assert_eq!(options(&host, "build", &flags), ["--a=b"]);
    assert_eq!(options(&host, "run", &flags), ["--a=b"]);
    assert_eq!(options(&host, "test", &flags), ["--a=b", "--a=t"]);
}

#[test]
fn a_quoted_value_with_a_space_is_one_token() {
    let host = Host::new().file("/ws/.bazelrc", "build \"--disk_cache=/d d\" --x\n");
    assert_eq!(options(&host, "build", &[]), ["--disk_cache=/d d", "--x"]);
}

fn last_value<'opts>(options: &'opts [String], flag: &str) -> Option<&'opts str> {
    let mut value = None;
    for (index, option) in options.iter().enumerate() {
        let next = options.get(index.saturating_add(1)).map(String::as_str);
        if let Some(found) = flag_value(option, next, flag) {
            value = Some(found);
        }
    }
    value
}

#[test]
fn import_path_joins_workspace_imports_per_component() {
    let ws = Path::new("/ws");
    assert_eq!(
        import_path("%workspace%/rc/nested/a.bazelrc", ws),
        ws.join("rc").join("nested").join("a.bazelrc")
    );
    assert_eq!(
        import_path("tools\\b.bazelrc", ws),
        ws.join("tools").join("b.bazelrc")
    );
}

#[test]
fn the_system_rc_is_under_program_data_on_windows_and_etc_elsewhere() {
    let env = |name: &str| (name == "ProgramData").then(|| "C:/ProgramData".to_owned());
    assert_eq!(
        system_rc(&env, Os::Windows),
        Some(PathBuf::from("C:/ProgramData").join("bazel.bazelrc"))
    );
    assert_eq!(system_rc(&|_| None, Os::Windows), None);
    assert_eq!(
        system_rc(&env, Os::Linux),
        Some(PathBuf::from("/etc/bazel.bazelrc"))
    );
    assert_eq!(
        system_rc(&env, Os::Macos),
        Some(PathBuf::from("/etc/bazel.bazelrc"))
    );
}

#[test]
fn lines_are_split_the_way_bazel_splits_them() {
    for (line, tokens) in [
        (r"build C:\Users\me", &["build", "C:Usersme"][..]),
        (r#"build "C:\\a b\"c" d"#, &["build", r#"C:\a b"c"#, "d"]),
        (
            r"build 'a\\b' c\ d \# # gone",
            &["build", r"a\b", "c d", "#"],
        ),
        ("build a#gone", &["build", "a"]),
        ("build 'a#b' \"\"", &["build", "a#b", ""]),
    ] {
        assert_eq!(tokenize(line), tokens, "{line}");
    }
}

#[test]
fn a_quoted_token_reads_back_unchanged() {
    for token in [
        r"--disk_cache=C:\Users\me\disk-cache",
        r"--disk_cache=C:\Users\Jane Doe\cache",
        r#"--test_env=A="b" 'c' #d"#,
        r"\\server\share\",
        "--plain=x",
        "",
    ] {
        let line = format!("build {}", quote(token));
        assert_eq!(tokenize(&line), ["build", token], "{line}");
    }
}
