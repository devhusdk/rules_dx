use std::path::{Path, PathBuf};

use super::{
    BootstrapError, Command, Options, default_install_dir, host_launcher, installed_name,
    is_plain_date, manifest_entry, parse_args, pinned, run,
};
use core::error::Error;
use core::time::Duration;
use dx_deploy_tools::Env;
use dx_os_sys_core::fs::link_entry;
use dx_path::host::Os;
use std::fs;
use std::fs::File;
use std::time::SystemTime;

#[test]
fn every_host_maps_to_the_launcher_its_bundle_carries() {
    assert_eq!(
        host_launcher("linux", "x86_64"),
        Some("bazelisk-linux-amd64")
    );
    assert_eq!(
        host_launcher("linux", "aarch64"),
        Some("bazelisk-linux-arm64")
    );
    assert_eq!(
        host_launcher("macos", "x86_64"),
        Some("bazelisk-darwin-amd64")
    );
    assert_eq!(
        host_launcher("macos", "aarch64"),
        Some("bazelisk-darwin-arm64")
    );
    assert_eq!(
        host_launcher("windows", "x86_64"),
        Some("bazelisk-windows-amd64.exe")
    );
    assert_eq!(
        host_launcher("windows", "aarch64"),
        Some("bazelisk-windows-arm64.exe")
    );
    assert_eq!(host_launcher("freebsd", "x86_64"), None);
    assert_eq!(host_launcher("windows", "x86"), None);
}

#[test]
fn a_manifest_line_splits_into_a_digest_and_a_name() {
    assert_eq!(
        manifest_entry("abc123  cargo.json"),
        Some(("abc123".to_owned(), "cargo.json".to_owned()))
    );
    assert_eq!(
        manifest_entry("  abc123   cargo.json  "),
        Some(("abc123".to_owned(), "cargo.json".to_owned()))
    );
}

#[test]
fn blank_and_comment_manifest_lines_name_nothing() {
    assert_eq!(manifest_entry(""), None);
    assert_eq!(manifest_entry("   "), None);
    assert_eq!(manifest_entry("# nothing pinned"), None);
    assert_eq!(manifest_entry("  # indented comment"), None);
}

#[test]
fn a_manifest_without_a_name_still_reports_the_digest() {
    assert_eq!(
        manifest_entry("abc123"),
        Some(("abc123".to_owned(), String::new()))
    );
}

#[test]
fn a_pinned_digest_is_found_by_file_name() {
    let manifest = "aaa  one.json\nbbb  two.json\nccc  three.json\n";
    assert_eq!(pinned(manifest, "two.json").as_deref(), Some("bbb"));
    assert_eq!(pinned(manifest, "missing.json"), None);
}

#[test]
fn the_last_manifest_line_is_read_without_a_trailing_newline() {
    let manifest = "aaa  one.json\nbbb  two.json";
    assert_eq!(pinned(manifest, "two.json").as_deref(), Some("bbb"));
}

fn refusal(options: &Options, os: &str, arch: &str) -> BootstrapError {
    run(options, os, arch).expect_err("bootstrap must be refused")
}

fn refused(options: &Options, os: &str, arch: &str) -> String {
    refusal(options, os, arch).to_string()
}

#[test]
fn a_missing_bundle_is_refused_before_anything_else() {
    let options = Options {
        bundle: None,
        advisory: None,
        install_dir: "/tmp/install".to_owned(),
        workspace: "/tmp/workspace".to_owned(),
    };
    assert_eq!(
        refused(&options, "linux", "x86_64"),
        "missing --bundle DIR (vendored offline bundle)"
    );
    let empty = Options {
        bundle: Some(String::new()),
        ..options
    };
    assert_eq!(
        refused(&empty, "linux", "x86_64"),
        "missing --bundle DIR (vendored offline bundle)"
    );
}

#[test]
fn a_bundle_dir_that_is_absent_is_refused() {
    let options = Options {
        bundle: Some("/nonexistent/offline/bundle".to_owned()),
        advisory: None,
        install_dir: "/tmp/install".to_owned(),
        workspace: "/tmp/workspace".to_owned(),
    };
    assert_eq!(
        refused(&options, "linux", "x86_64"),
        "bundle dir does not exist: /nonexistent/offline/bundle"
    );
}

#[test]
fn a_bundle_without_a_bazelisk_dir_is_refused() {
    let root = dx_test_scratch::tempdir("dx-bootstrap-shape-");
    let options = Options {
        bundle: Some(root.path().to_string_lossy().into_owned()),
        advisory: None,
        install_dir: root.path().join("bin").to_string_lossy().into_owned(),
        workspace: root.path().to_string_lossy().into_owned(),
    };
    assert_eq!(
        refused(&options, "linux", "x86_64"),
        format!(
            "bundle has no bazelisk/ dir: {}",
            options.bundle.as_deref().unwrap()
        )
    );
}

#[test]
fn an_unsupported_host_is_refused() {
    let root = dx_test_scratch::tempdir("dx-bootstrap-host-");
    fs::create_dir_all(root.path().join("bazelisk")).expect("bazelisk dir");
    let options = Options {
        bundle: Some(root.path().to_string_lossy().into_owned()),
        advisory: None,
        install_dir: root.path().join("bin").to_string_lossy().into_owned(),
        workspace: root.path().to_string_lossy().into_owned(),
    };
    assert_eq!(
        refused(&options, "plan9", "risc-v"),
        "unsupported host plan9-risc-v"
    );
    assert!(matches!(
        refusal(&options, "plan9", "risc-v"),
        BootstrapError::UnsupportedHost(..)
    ));
}

fn bundle_with_launcher(name: &str, bytes: &[u8]) -> (dx_test_scratch::TempDir, Options) {
    let root = dx_test_scratch::tempdir(name);
    let options = stage_bundle(root.path(), bytes);
    (root, options)
}

fn stage_bundle(root: &Path, bytes: &[u8]) -> Options {
    let bazelisk = root.join("bazelisk");
    fs::create_dir_all(&bazelisk).expect("bazelisk dir");
    let asset = host_launcher("linux", "x86_64").expect("launcher");
    fs::write(bazelisk.join(asset), bytes).expect("launcher");
    let sum = dx_digest::sha256_file_hex(&bazelisk.join(asset)).expect("digest");
    fs::write(bazelisk.join("SHA256SUMS"), format!("{sum}  {asset}\n")).expect("manifest");
    Options {
        bundle: Some(root.to_string_lossy().into_owned()),
        advisory: None,
        install_dir: root.join("bin").to_string_lossy().into_owned(),
        workspace: root.join("ws").to_string_lossy().into_owned(),
    }
}

#[test]
fn a_non_utf8_launcher_is_installed_byte_for_byte() {
    let bytes = [0x7f, b'E', b'L', b'F', 0xff, 0x80, 0x00, 0xc3, 0x28];
    let (root, options) = bundle_with_launcher("dx-bootstrap-binary-", &bytes);
    run(&options, "linux", "x86_64").expect("bootstrap");
    let installed = fs::read(root.path().join("bin").join("bazel")).expect("installed launcher");
    assert_eq!(installed, bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(root.path().join("bin").join("bazel"))
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0o111);
    }
}

#[test]
fn a_launcher_that_cannot_be_copied_is_reported() {
    let (root, options) = bundle_with_launcher("dx-bootstrap-copyfail-", b"\xff\xfe");
    fs::create_dir_all(root.path().join("bin").join("bazel")).expect("blocking dir");
    let error = refusal(&options, "linux", "x86_64");
    assert!(error.to_string().starts_with("cannot copy "), "{error}");
    assert!(matches!(error, BootstrapError::Copy(..)), "{error:?}");
    assert!(Error::source(&error).is_some());
}

#[test]
fn a_bundle_without_a_manifest_is_refused() {
    let (root, options) = bundle_with_launcher("dx-bootstrap-nomanifest-", b"launcher");
    fs::remove_file(root.path().join("bazelisk").join("SHA256SUMS")).expect("remove manifest");
    let manifest = fs::canonicalize(root.path())
        .expect("root")
        .join("bazelisk")
        .join("SHA256SUMS");
    assert_eq!(
        refused(&options, "linux", "x86_64"),
        format!("missing manifest: {}", manifest.display())
    );
    assert!(!root.path().join("bin").join("bazel").exists());
}

#[test]
fn a_manifest_that_does_not_pin_the_host_launcher_is_refused() {
    let (root, options) = bundle_with_launcher("dx-bootstrap-unpinned-", b"launcher");
    let bazelisk = root.path().join("bazelisk");
    fs::write(bazelisk.join("other"), b"other").expect("other file");
    let sum = dx_digest::sha256_file_hex(&bazelisk.join("other")).expect("digest");
    fs::write(bazelisk.join("SHA256SUMS"), format!("{sum}  other\n")).expect("manifest");
    assert_eq!(
        refused(&options, "linux", "x86_64"),
        "manifest does not pin this host launcher: bazelisk-linux-amd64"
    );
    assert!(!root.path().join("bin").join("bazel").exists());
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn help_is_its_own_command() {
    assert!(matches!(
        parse_args(&args(&["-h"]), &Env::default()),
        Ok(Command::Help)
    ));
    assert!(matches!(
        parse_args(&args(&["--help"]), &Env::default()),
        Ok(Command::Help)
    ));
}

#[test]
fn a_bad_argument_is_a_plain_refusal() {
    let unknown = parse_args(&args(&["--nope"]), &Env::default()).expect_err("unknown flag");
    assert!(matches!(unknown, BootstrapError::UnknownArgument(_)));
    assert_eq!(unknown.to_string(), "unknown argument '--nope'");
    let error = parse_args(&args(&["--bundle"]), &Env::default()).expect_err("flag without value");
    assert!(matches!(error, BootstrapError::FlagNeedsDir(_)));
    assert_eq!(error.to_string(), "--bundle needs a DIR");
}

#[test]
fn flags_parse_into_bootstrap_options() {
    let parsed = parse_args(
        &args(&[
            "--bundle",
            "b",
            "--advisory",
            "a",
            "--install-dir",
            "i",
            "--workspace",
            "w",
        ]),
        &Env::default(),
    );
    assert_eq!(
        parsed.expect("options"),
        Command::Bootstrap(Options {
            bundle: Some("b".to_owned()),
            advisory: Some("a".to_owned()),
            install_dir: "i".to_owned(),
            workspace: "w".to_owned(),
        })
    );
}

#[test]
fn the_default_install_dir_is_under_home_then_userprofile() {
    let bin = |base: &str| {
        PathBuf::from(base)
            .join(".local")
            .join("bin")
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(
        default_install_dir(Some("/home/a"), Some("/users/b")),
        Some(bin("/home/a"))
    );
    assert_eq!(
        default_install_dir(None, Some("/users/b")),
        Some(bin("/users/b"))
    );
    assert_eq!(
        default_install_dir(Some(""), Some("/users/b")),
        Some(bin("/users/b"))
    );
    assert_eq!(default_install_dir(None, None), None);
    assert_eq!(default_install_dir(Some(""), Some("")), None);
}

#[test]
fn the_install_dir_defaults_from_the_given_env() {
    let env = Env::from([("HOME", "/home/a"), ("USERPROFILE", "/users/b")]);
    let Ok(Command::Bootstrap(options)) = parse_args(&args(&[]), &env) else {
        panic!("bootstrap options");
    };
    assert_eq!(
        options.install_dir,
        default_install_dir(Some("/home/a"), None).expect("dir")
    );
    assert!(matches!(
        parse_args(&args(&[]), &Env::default()),
        Err(BootstrapError::NoInstallDir)
    ));
}

#[test]
fn a_plain_date_is_a_real_calendar_day() {
    for good in ["2026-01-01", "2024-02-29", "2000-02-29", "2026-12-31"] {
        assert!(is_plain_date(good), "{good}");
    }
    for bad in [
        "",
        "2026-1-01",
        "2026/01/01",
        "2026-13-01",
        "2026-00-10",
        "2026-01-00",
        "2026-04-31",
        "2026-02-29",
        "1900-02-29",
        "2026-01-3a",
        "202a-01-01",
        "2026-0a-01",
        "+026-01-01",
        " 2026-01-01",
        "2026-01-011",
        "2026-01-\u{e9}1",
    ] {
        assert!(!is_plain_date(bad), "{bad}");
    }
}

#[test]
fn an_old_staging_file_from_an_interrupted_install_is_removed() {
    let (root, options) = bundle_with_launcher("dx-bootstrap-stale-", b"launcher");
    let bin = root.path().join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let stale = bin.join(".bazel.abc.tmp");
    fs::write(&stale, b"partial").expect("stale file");
    let long_ago = SystemTime::now() - Duration::from_hours(2);
    File::options()
        .write(true)
        .open(&stale)
        .expect("open stale")
        .set_modified(long_ago)
        .expect("age stale");
    run(&options, "linux", "x86_64").expect("bootstrap");
    assert!(!stale.exists());
    assert!(bin.join("bazel").exists());
}

fn fetched_day(root: &Path, day: &str) -> PathBuf {
    let dir = root.join("fetched").join(day);
    fs::create_dir_all(dir.join("trivy").join("db")).expect("trivy dir");
    fs::write(dir.join("cargo.json"), b"[]").expect("cargo advisories");
    fs::write(dir.join("trivy").join("db").join("metadata.json"), b"{}").expect("trivy");
    dir
}

fn advisory_dir(options: &Options, day: &str) -> PathBuf {
    Path::new(&options.workspace)
        .join(".dx")
        .join("local")
        .join("advisory")
        .join(day)
}

#[test]
fn bootstrap_without_advisory_data_installs_only_the_launcher() {
    let (root, options) = bundle_with_launcher("dx-bootstrap-launcher-only-", b"launcher");
    run(&options, "linux", "x86_64").expect("bootstrap");
    assert!(root.path().join("bin").join("bazel").is_file());
    assert!(!Path::new(&options.workspace).join(".dx").exists());
}

#[test]
fn a_fetched_advisory_day_is_copied_whole_into_the_workspace() {
    let (root, mut options) = bundle_with_launcher("dx-bootstrap-advisory-", b"launcher");
    let fetched = fetched_day(root.path(), "2026-01-01");
    options.advisory = Some(fetched.to_string_lossy().into_owned());
    run(&options, "linux", "x86_64").expect("bootstrap");
    let copied = advisory_dir(&options, "2026-01-01");
    assert_eq!(fs::read(copied.join("cargo.json")).expect("cargo"), b"[]");
    assert_eq!(
        fs::read(copied.join("trivy").join("db").join("metadata.json")).expect("trivy"),
        b"{}"
    );
}

#[test]
fn read_only_advisory_data_copies_twice() {
    let (root, mut options) = bundle_with_launcher("dx-bootstrap-read-only-", b"launcher");
    let fetched = fetched_day(root.path(), "2026-01-01");
    let asset = host_launcher("linux", "x86_64").expect("launcher");
    for path in [
        root.path().join("bazelisk").join(asset),
        fetched.join("cargo.json"),
    ] {
        let mut permissions = fs::metadata(&path).expect("metadata").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).expect("read-only");
    }
    options.advisory = Some(fetched.to_string_lossy().into_owned());
    run(&options, "linux", "x86_64").expect("bootstrap");
    run(&options, "linux", "x86_64").expect("bootstrap");
    let copied = advisory_dir(&options, "2026-01-01").join("cargo.json");
    assert_eq!(fs::read(&copied).expect("cargo"), b"[]");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&copied)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o644);
    }
}

#[test]
fn advisory_data_that_is_not_a_fetched_day_is_refused_before_install() {
    let (root, mut options) = bundle_with_launcher("dx-bootstrap-not-a-day-", b"launcher");
    let fetched = fetched_day(root.path(), "latest");
    let raw = fetched.to_string_lossy().into_owned();
    options.advisory = Some(raw.clone());
    let error = refusal(&options, "linux", "x86_64");
    assert!(
        matches!(error, BootstrapError::AdvisoryNotADay(_)),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!("advisory dir must be a .dx/local/advisory/YYYY-MM-DD day: {raw}")
    );
    assert!(!root.path().join("bin").exists());
    options.advisory = Some("/nonexistent/advisory/2026-01-01".to_owned());
    assert_eq!(
        refused(&options, "linux", "x86_64"),
        "advisory dir does not exist: /nonexistent/advisory/2026-01-01"
    );
}

#[test]
fn a_link_in_advisory_data_is_refused() {
    let targets: &[&str] = if Os::host().is_windows() {
        &["trivy"]
    } else {
        &["trivy", "cargo.json"]
    };
    for target in targets {
        let (root, mut options) = bundle_with_launcher("dx-bootstrap-link-", b"launcher");
        let fetched = fetched_day(root.path(), "2026-01-01");
        let link = fetched.join("npm.json");
        link_entry(&fetched.join(target), &link).expect("link");
        options.advisory = Some(fetched.to_string_lossy().into_owned());
        let error = refusal(&options, "linux", "x86_64");
        assert!(
            matches!(error, BootstrapError::AdvisoryEntry(ref path) if *path == link),
            "{target}: {error:?}"
        );
    }
}

#[test]
fn the_installed_bazel_keeps_the_exe_suffix_of_its_launcher() {
    assert_eq!(installed_name("bazelisk-windows-amd64.exe"), "bazel.exe");
    assert_eq!(installed_name("bazelisk-windows-arm64.exe"), "bazel.exe");
    assert_eq!(installed_name("bazelisk-linux-amd64"), "bazel");
    assert_eq!(installed_name("bazelisk-darwin-arm64"), "bazel");
}
