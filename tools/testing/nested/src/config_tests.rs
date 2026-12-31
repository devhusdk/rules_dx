use crate::config::{
    Config, PINNED_ENV, REMOTE_RC, SHARED_ENV, TMPDIR_ENV, WINDOWS_SYMLINKS_ENV, WindowsSymlinks,
    names_uploads, pinned_bazel, resolve_runfile, trust_options,
};
use crate::layout::nested_root;
use core::cell::RefCell;
use dx_path::host::Os;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

struct Fixture {
    dir: dx_test_scratch::TempDir,
}

impl Fixture {
    fn config(&self, vars: &[(&'static str, &str)]) -> Config {
        let mut all = vec![
            (TMPDIR_ENV, self.tmpdir().into_os_string()),
            (PINNED_ENV, self.dir.path().join("bazel").into_os_string()),
        ];
        all.extend(
            vars.iter()
                .map(|&(key, value)| (key, OsString::from(value))),
        );
        Config::from_parts(&lookup(all), &resolve).expect("config")
    }
    fn new() -> Self {
        let dir = dx_test_scratch::tempdir("nested-config-");
        fs::write(dir.path().join("bazel"), "").expect("write bazel");
        Self { dir }
    }

    fn tmpdir(&self) -> PathBuf {
        self.dir.path().join("tmp")
    }
}

fn lookup(vars: Vec<(&'static str, OsString)>) -> impl Fn(&str) -> Option<OsString> {
    move |name| {
        vars.iter()
            .find(|entry| entry.0 == name)
            .map(|entry| entry.1.clone())
    }
}

fn resolve(_name: &str, key: &str) -> Result<PathBuf, String> {
    Ok(PathBuf::from(key))
}

const TARGET_SET_ENV: &[&str] = &["DX_NESTED_BAZEL_PINNED", "DX_NESTED_BAZEL_SHIM"];

#[test]
fn the_config_derives_the_root_from_the_test_tmpdir_and_fails_without_one() {
    let fixture = Fixture::new();
    let tmpdir = fixture.tmpdir();
    assert_eq!(
        fixture.config(&[]).root,
        nested_root(Os::host(), &tmpdir, None, &|_| true)
    );
    let bazel = fixture.dir.path().join("bazel").into_os_string();
    let error =
        Config::from_parts(&lookup(vec![(PINNED_ENV, bazel)]), &resolve).expect_err("no tmpdir");
    assert_eq!(
        error,
        "TEST_TMPDIR is not set; a nested Bazel runs only inside a test"
    );
}

#[test]
fn the_config_takes_the_outputs_directory_of_the_test() {
    let fixture = Fixture::new();
    assert_eq!(fixture.config(&[]).outputs, None);
    assert_eq!(
        fixture
            .config(&[("TEST_UNDECLARED_OUTPUTS_DIR", "/out")])
            .outputs,
        Some(PathBuf::from("/out"))
    );
}

#[test]
fn the_config_takes_the_heap_override() {
    let fixture = Fixture::new();
    assert_eq!(fixture.config(&[]).heap, "1g");
    assert_eq!(fixture.config(&[("DX_NESTED_BAZEL_HEAP", "")]).heap, "1g");
    assert_eq!(fixture.config(&[("DX_NESTED_BAZEL_HEAP", "4g")]).heap, "4g");
}

#[test]
fn the_config_shares_the_cache_root_only_when_one_is_named() {
    let fixture = Fixture::new();
    let shared = fixture.dir.path().join("shared");
    let root = shared.to_string_lossy().into_owned();
    assert_eq!(fixture.config(&[]).shared, None);
    assert_eq!(fixture.config(&[(SHARED_ENV, "")]).shared, None);
    assert_eq!(fixture.config(&[(SHARED_ENV, &root)]).shared, Some(shared));
}

#[test]
fn the_config_reads_the_remote_rc_only_when_the_shared_root_holds_one() {
    let fixture = Fixture::new();
    let shared = fixture.dir.path().join("shared");
    let root = shared.to_string_lossy().into_owned();
    fs::create_dir_all(&shared).expect("shared root");
    assert_eq!(fixture.config(&[(SHARED_ENV, &root)]).remote, None);
    let rc = shared.join(REMOTE_RC);
    fs::write(&rc, "").expect("write the remote rc");
    assert_eq!(
        fixture.config(&[(SHARED_ENV, &root)]).remote,
        Some(rc.clone())
    );
    assert!(!names_uploads(&rc));
    fs::write(
        &rc,
        "common --remote_cache=grpcs://x\ncommon --remote_upload_local_results\n",
    )
    .expect("write the remote rc");
    assert!(names_uploads(&rc));
    assert_eq!(fixture.config(&[]).remote, None);
}

#[test]
fn the_config_takes_the_declared_symlink_mode_only_on_windows() {
    let fixture = Fixture::new();
    for (vars, mode) in [
        (&[][..], WindowsSymlinks::On),
        (&[(WINDOWS_SYMLINKS_ENV, "on")], WindowsSymlinks::On),
        (&[(WINDOWS_SYMLINKS_ENV, "off")], WindowsSymlinks::Off),
    ] {
        let expected = (Os::host() == Os::Windows).then_some(mode);
        assert_eq!(fixture.config(vars).windows_symlinks, expected, "{vars:?}");
    }
    assert_eq!(
        WindowsSymlinks::declared(Some("1")),
        Err("DX_WINDOWS_SYMLINKS must be on or off, got \"1\"".to_owned())
    );
}

#[test]
fn a_symlink_mode_the_test_does_not_declare_fails_it() {
    use WindowsSymlinks::{Off, On};
    assert_eq!(On.matches_runfiles(true), Ok(()));
    assert_eq!(Off.matches_runfiles(false), Ok(()));
    assert_eq!(
        On.matches_runfiles(false),
        Err("Bazel runs with --nowindows_enable_symlinks, but the test declares --windows_enable_symlinks; run Bazel with both --nowindows_enable_symlinks and --test_env=DX_WINDOWS_SYMLINKS=off".to_owned())
    );
    assert_eq!(
        Off.matches_runfiles(true),
        Err("Bazel runs with --windows_enable_symlinks, but the test declares --nowindows_enable_symlinks; run Bazel with both --windows_enable_symlinks and --test_env=DX_WINDOWS_SYMLINKS=on".to_owned())
    );
}

#[test]
fn pinned_bazel_rejects_a_missing_binary() {
    let dir = dx_test_scratch::tempdir("nested-pinned-missing-");
    let missing = dir.path().join("missing/bazel");
    assert_eq!(
        pinned_bazel(missing.clone()).expect_err("missing pinned"),
        format!("DX_NESTED_BAZEL_PINNED {} is not a file", missing.display())
    );
}

#[test]
fn the_config_fails_without_a_pinned_binary_whatever_is_on_path() {
    let dir = dx_test_scratch::tempdir("nested-unpinned-");
    for name in ["bazel", "bazelisk"] {
        fs::write(dir.path().join(name), "").expect("write");
    }
    let host = dir.path().join("bazel").into_os_string();
    for pinned in [None, Some(OsString::new())] {
        let mut all = vec![
            (TMPDIR_ENV, dir.path().join("tmp").into_os_string()),
            ("DX_NESTED_BAZEL", host.clone()),
            ("PATH", dir.path().as_os_str().to_owned()),
        ];
        all.extend(pinned.map(|value| (PINNED_ENV, value)));
        assert_eq!(
            Config::from_parts(&lookup(all), &resolve).expect_err("unpinned"),
            "DX_NESTED_BAZEL_PINNED is not set; declare the test with nested_bazel_test"
        );
    }
}

#[test]
fn config_reports_a_pinned_key_missing_from_the_runfiles() {
    let fixture = Fixture::new();
    let all = vec![
        (TMPDIR_ENV, fixture.tmpdir().into_os_string()),
        (PINNED_ENV, OsString::from("nested_bazel_x/file/bazel")),
    ];
    let error = Config::from_parts(&lookup(all), &|name, key| {
        Err(format!("{name} {key} is not in the runfiles"))
    })
    .expect_err("unresolved pinned");
    assert_eq!(
        error,
        "DX_NESTED_BAZEL_PINNED nested_bazel_x/file/bazel is not in the runfiles"
    );
}

#[test]
fn config_uses_the_resolved_pinned_binary() {
    let fixture = Fixture::new();
    let pinned = fixture.dir.path().join("bazel");
    let all = vec![
        (TMPDIR_ENV, fixture.tmpdir().into_os_string()),
        (PINNED_ENV, pinned.clone().into_os_string()),
    ];
    let config = Config::from_parts(&lookup(all), &resolve).expect("config");
    assert_eq!(config.bazel, pinned);
}

#[test]
fn resolve_pinned_names_the_variable() {
    let error = resolve_runfile(PINNED_ENV, "no_such_repo/file/bazel").expect_err("absent");
    assert!(
        error.starts_with("DX_NESTED_BAZEL_PINNED no_such_repo/file/bazel is not in the runfiles"),
        "{error}"
    );
}

fn env_names_from_parts() -> Vec<String> {
    let dir = dx_test_scratch::tempdir("dx-tools-testing-nested-");
    let bazel = dir.path().join("bazel");
    fs::write(&bazel, "").expect("write bazel");
    let asked = RefCell::new(Vec::new());
    let lookup = |name: &str| {
        asked.borrow_mut().push(name.to_owned());
        Some(match name {
            TMPDIR_ENV => dir.path().join("tmp").into_os_string(),
            PINNED_ENV => bazel.clone().into_os_string(),
            WINDOWS_SYMLINKS_ENV => OsString::from("off"),
            _ => OsString::from("1"),
        })
    };
    let resolve = |_: &str, key: &str| Ok(PathBuf::from(key));
    let _config = Config::from_parts(&lookup, &resolve).expect("config");
    let mut names: Vec<String> = asked
        .into_inner()
        .into_iter()
        .filter(|name| name.starts_with("DX_NESTED_BAZEL"))
        .collect();
    names.sort();
    names.dedup();
    names
}

#[test]
fn root_bazelrc_forwards_each_env_name_from_parts_reads() {
    let key = env::var("DX_TEST_ROOT_BAZELRC").expect("DX_TEST_ROOT_BAZELRC");
    let path = resolve_runfile("DX_TEST_ROOT_BAZELRC", &key).expect("root bazelrc");
    let rc = dx_testing::read(&path);
    let forwarded: Vec<&str> = rc
        .lines()
        .filter_map(|raw| {
            let line = raw.trim();
            line.strip_prefix("test --test_env=")
                .or_else(|| line.strip_prefix("common --test_env="))
                .or_else(|| line.strip_prefix("build --test_env="))
        })
        .collect();
    let names = env_names_from_parts();
    assert!(
        names.iter().any(|name| name == "DX_NESTED_BAZEL_HEAP"),
        "no env names found in from_parts: {names:?}"
    );
    for name in names
        .iter()
        .filter(|name| !TARGET_SET_ENV.contains(&name.as_str()))
    {
        assert!(
            forwarded.contains(&name.as_str()),
            "{name} is read by from_parts but the root .bazelrc has no `build --test_env={name}`"
        );
    }
}

#[test]
fn only_the_trust_store_flags_of_the_system_rc_reach_the_nested_server() {
    let dir = dx_test_scratch::tempdir("nested-trust-");
    let rc = dir.path().join("bazel.bazelrc");
    assert_eq!(trust_options(&rc), Ok(Vec::new()));
    fs::write(
        &rc,
        "# startup --host_jvm_args=-Djavax.net.ssl.trustStore=/commented\n\
         common --host_jvm_args=-Djavax.net.ssl.trustStore=/common\n\
         startup --host_jvm_args=-Xmx9g --host_jvm_args=-Djavax.net.ssl.trustStore=/ca\n\
         startup --host_jvm_args=-Djavax.net.ssl.trustStoreType=JKS # --host_jvm_args=-Djavax.net.ssl.x\n",
    )
    .expect("write rc");
    assert_eq!(
        trust_options(&rc),
        Ok(vec![
            "--host_jvm_args=-Djavax.net.ssl.trustStore=/ca".to_owned(),
            "--host_jvm_args=-Djavax.net.ssl.trustStoreType=JKS".to_owned(),
        ])
    );
    let error = trust_options(dir.path()).expect_err("a directory is not an rc file");
    assert!(error.starts_with("cannot read "), "{error}");
}
