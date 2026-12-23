use super::*;
use quality_exec_schema::spawn;
use std::time::{Duration, UNIX_EPOCH};

fn pair(key: &str, value: &str) -> (OsString, OsString) {
    (OsString::from(key), OsString::from(value))
}

fn value_of(env: &[(OsString, OsString)], key: &str) -> Option<OsString> {
    env.iter().find(|row| row.0 == key).map(|row| row.1.clone())
}

fn hostile_ambient() -> Vec<(OsString, OsString)> {
    vec![
        pair("TMPDIR", "/evil-tmpdir"),
        pair("TEMP", "/evil-temp"),
        pair("TMP", "/evil-tmp"),
        pair("PATH", "/evil-bin"),
        pair("HOME", "/evil-home"),
        pair("USERPROFILE", "C:\\evil"),
        pair("APPDATA", "C:\\evil-appdata"),
        pair("LOCALAPPDATA", "C:\\evil-local"),
        pair("PYTHONPATH", "/evil-py"),
        pair("PYTHONHOME", "/evil-home-py"),
        pair("NODE_OPTIONS", "--evil"),
        pair("NODE_PATH", "/evil-node"),
        pair("XDG_CONFIG_HOME", "/evil-xdg"),
        pair("HADOLINT_IGNORE", "DL3008"),
        pair("SystemRoot", "C:\\Windows"),
    ]
}

#[test]
fn hermetic_env_is_deterministic_for_an_empty_ambient() {
    let ambient: Vec<(OsString, OsString)> = Vec::new();
    let env = hermetic_env(
        Path::new("/tmp/dx"),
        &[pair("LD_LIBRARY_PATH", "/lib")],
        &ambient,
    );
    assert_eq!(
        env,
        vec![
            pair("TMPDIR", "/tmp/dx"),
            pair("TEMP", "/tmp/dx"),
            pair("TMP", "/tmp/dx"),
            pair("LANG", "C.UTF-8"),
            pair("TZ", "UTC"),
            pair("SOURCE_DATE_EPOCH", "315532800"),
            pair("PYTHONHASHSEED", "0"),
            pair("LD_LIBRARY_PATH", "/lib"),
        ]
    );
}

#[test]
fn hermetic_env_pins_temp_over_ambient_and_extra() {
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        let env = build_env(
            Path::new("/tmp/dx"),
            &[pair("TMPDIR", "/evil"), pair("Temp", "/evil")],
            &hostile_ambient(),
            os,
        );
        for key in ["TMPDIR", "TEMP", "TMP"] {
            assert_eq!(
                value_of(&env, key),
                Some(OsString::from("/tmp/dx")),
                "{key} stays pinned ({os:?})"
            );
        }
    }
}

#[test]
fn hermetic_env_pins_locale_and_time() {
    let ambient: Vec<(OsString, OsString)> = Vec::new();
    let env = hermetic_env(
        Path::new("/tmp/dx"),
        &[
            pair("LANG", "de_DE.UTF-8"),
            pair("TZ", "Europe/Berlin"),
            pair("LC_ALL", "de_DE.UTF-8"),
        ],
        &ambient,
    );
    assert_eq!(
        env.iter().filter(|row| row.0 == "LANG").count(),
        1,
        "exactly one LANG"
    );
    assert_eq!(
        env.iter().filter(|row| row.0 == "TZ").count(),
        1,
        "exactly one TZ"
    );
    assert!(env.contains(&pair("LANG", "C.UTF-8")));
    assert!(env.contains(&pair("TZ", "UTC")));
    assert!(env.contains(&pair("LC_ALL", "de_DE.UTF-8")));
}

#[test]
fn a_python_tool_stamps_and_hashes_alike_in_every_run() {
    let session = dx_test_scratch::tempdir("a_python_tool_stamps_and_hashes_alike");
    let root = session.path();
    let ambient: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let env = hermetic_env(root, &[], &ambient);
    let source = dx_test_scratch::write_at(root, "tool.py", "");
    let script = "import py_compile, sys; \
                  print(hash('dx'), open(py_compile.compile(sys.argv[1]), 'rb').read()[4:16])";
    let argv = [
        dx_testing::env_file("DX_TEST_PYTHON").into_os_string(),
        OsString::from("-c"),
        OsString::from(script),
        source.clone().into_os_string(),
    ];
    let runs = [1, 1_000_000_000].map(|seconds| {
        dx_test_scratch::set_modified(&source, UNIX_EPOCH + Duration::from_secs(seconds))
            .expect("source time");
        let run = spawn::run(&argv, root, &env, dx_test_wait::time_left()).expect("python runs");
        assert_eq!(run.exit, Ok(0), "{}", String::from_utf8_lossy(&run.stderr));
        String::from_utf8(run.stdout).expect("text")
    });
    assert_eq!(runs[0], runs[1]);
}

#[test]
fn hermetic_env_never_leaks_user_profile_or_config_discovery() {
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        let env = build_env(Path::new("/tmp/dx"), &[], &hostile_ambient(), os);
        for key in [
            "PATH",
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "PYTHONPATH",
            "PYTHONHOME",
            "NODE_OPTIONS",
            "NODE_PATH",
            "XDG_CONFIG_HOME",
            "HADOLINT_IGNORE",
        ] {
            assert!(
                env.iter()
                    .all(|row| fold_env_key(&row.0, os) != fold_env_key(OsStr::new(key), os)),
                "{key} never leaks ({os:?})"
            );
        }
    }
}

#[test]
fn hermetic_env_inherits_only_system_root_on_windows() {
    let unix = build_env(Path::new("/tmp/dx"), &[], &hostile_ambient(), Os::Linux);
    assert!(
        unix.iter().all(|row| &row.0 != "SystemRoot"),
        "unix inherits nothing"
    );
    let windows = build_env(Path::new("/tmp/dx"), &[], &hostile_ambient(), Os::Windows);
    assert_eq!(
        value_of(&windows, "SystemRoot"),
        Some(OsString::from("C:\\Windows"))
    );
    assert_eq!(
        windows
            .iter()
            .filter(|row| fold_env_key(&row.0, Os::Windows) == "SYSTEMROOT")
            .count(),
        1,
        "exactly one system root"
    );
}

#[test]
fn hermetic_env_prefers_explicit_extra_over_inherited_system_root() {
    let env = build_env(
        Path::new("/tmp/dx"),
        &[pair("SystemRoot", "D:\\alternate")],
        &hostile_ambient(),
        Os::Windows,
    );
    assert_eq!(
        value_of(&env, "SystemRoot"),
        Some(OsString::from("D:\\alternate"))
    );
}

#[test]
fn hermetic_env_collapses_conflicting_casing_deterministically() {
    let env = build_env(
        Path::new("/tmp/dx"),
        &[pair("Path", "/first"), pair("PATH", "/second")],
        &[pair("SystemRoot", "C:\\one"), pair("SYSTEMROOT", "C:\\two")],
        Os::Windows,
    );
    assert_eq!(value_of(&env, "Path"), Some(OsString::from("/first")));
    assert_eq!(
        env.iter()
            .filter(|row| fold_env_key(&row.0, Os::Windows) == "PATH")
            .count(),
        1,
        "one PATH folding"
    );
    assert_eq!(
        value_of(&env, "SystemRoot"),
        Some(OsString::from("C:\\one"))
    );
}
