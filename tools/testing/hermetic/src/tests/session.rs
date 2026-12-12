use super::fixture_session;
use crate::constants::ACTION_FLAGS;
use crate::manifest::{Expect, Net};
use crate::session::{Probe, Session};
use dx_path::host::Os;
use std::fs;
use std::path::{Path, PathBuf};

fn fixture_probe() -> Probe<'static> {
    Probe {
        name: "hermetic_test".to_owned(),
        net: Net::Denied,
        home: Path::new("/q/home"),
        output_root: Path::new("/q/cold"),
        repos: Path::new("/q/repos"),
        command: "test",
        targets: vec!["//...".to_owned()],
        extra: vec!["--test_output=errors".to_owned()],
        expect: Expect::Pass,
    }
}

#[test]
fn hermetic_test_builds_generate_check_only_with_coverage_targets() {
    let mut session = fixture_session();
    assert_eq!(session.hermetic_test_targets(), ["//..."]);
    session.manifest.coverage = vec!["//lib:t".to_owned()];
    let label = format!("@{}//dx:generate_check", session.manifest.repo_name);
    assert_eq!(
        session.hermetic_test_targets(),
        ["//...".to_owned(), label.clone()]
    );
    let probe = Probe {
        targets: session.hermetic_test_targets(),
        ..fixture_probe()
    };
    let argv = session.bazel_tail(&probe);
    assert_eq!(argv.last(), Some(&label));
}

#[cfg(unix)]
#[test]
fn each_output_root_has_its_own_dx_disk_cache() {
    let session = fixture_session();
    let cache = |root: &str, command: &'static str| {
        let probe = Probe {
            output_root: Path::new(root),
            command,
            ..fixture_probe()
        };
        session
            .bazel_tail(&probe)
            .into_iter()
            .filter(|arg| arg.starts_with("--disk_cache="))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        cache("/q/warm", "coverage"),
        ["--disk_cache=/q/warm_cache/dx/disk-cache"]
    );
    assert_eq!(cache("/q/cold", "cquery"), Vec::<String>::new());
}

#[test]
fn probes_carry_the_dx_settings_only_on_build_like_verbs_of_a_rust_consumer() {
    let scratch = dx_test_scratch::tempdir("dx-hermetic-settings");
    let session = Session {
        workspace: scratch.path().to_path_buf(),
        ..fixture_session()
    };
    let settings = dx_process::head_settings("r");
    let carried_by = |candidate: &Session| {
        ["cquery", "build", "query", "fetch"].map(|command| {
            let argv = candidate.bazel_tail(&Probe {
                command,
                ..fixture_probe()
            });
            let carried = settings
                .iter()
                .filter(|setting| argv.contains(setting))
                .count();
            (command, carried)
        })
    };
    let none = [("cquery", 0), ("build", 0), ("query", 0), ("fetch", 0)];
    assert_eq!(carried_by(&session), none);
    fs::create_dir_all(scratch.path().join(".dx")).unwrap();
    let preset = settings.iter().map(|setting| format!("build {setting}\n"));
    fs::write(
        scratch.path().join(dx_preset::PRESET_FILE),
        preset.collect::<String>(),
    )
    .unwrap();
    assert_eq!(
        carried_by(&session),
        [("cquery", 2), ("build", 2), ("query", 0), ("fetch", 0)]
    );
}

#[cfg(unix)]
#[test]
fn bazel_argv_pins_startup_and_build_flags_before_the_targets() {
    let argv = fixture_session().bazel_argv(&fixture_probe());
    for item in [
        "HOME=/q/home",
        "PATH=/q/applets",
        "BAZELISK_HOME=/q/bazelisk",
        "XDG_CACHE_HOME=/q/cold_cache",
        "BAZEL_SH=/bin/bash",
    ] {
        assert!(argv[..10].iter().any(|arg| arg == item), "{item}: {argv:?}");
    }
    let gc_size = format!(
        "--experimental_disk_cache_gc_max_size={}",
        dx_process::rc::DISK_CACHE_GC_MAX_SIZE
    );
    let gc_age = format!(
        "--experimental_disk_cache_gc_max_age={}",
        dx_process::rc::DISK_CACHE_GC_MAX_AGE
    );
    let position = |flag: &str| {
        argv.iter()
            .position(|arg| arg == flag)
            .unwrap_or_else(|| panic!("{flag} missing: {argv:?}"))
    };
    assert!(position("--output_user_root=/q/cold") < position("test"));
    assert!(position("--nosystem_rc") < position("test"));
    assert!(position("test") < position("--repository_cache=/q/repos"));
    assert!(position("--sandbox_default_allow_network=false") < position("--"));
    assert!(position("--disk_cache=/q/cold_cache/dx/disk-cache") < position("--"));
    for flag in [gc_size, gc_age] {
        assert!(position(&flag) < position("--"), "{flag}");
    }
    assert_eq!(argv[position("--") + 1..], ["//..."]);
    assert!(argv[9].contains("shutdown"), "{}", argv[9]);
}

#[test]
fn probes_run_the_resolved_bazel_when_it_differs_from_bazelisk() {
    let mut session = fixture_session();
    session.bazel = PathBuf::from("/q/bazelisk/downloads/bazel.exe");
    assert_eq!(
        session.bazel_tail(&fixture_probe())[0],
        "/q/bazelisk/downloads/bazel.exe"
    );
}

#[test]
fn mod_probes_carry_no_build_flags() {
    let session = fixture_session();
    let probe = Probe {
        command: "mod",
        targets: vec!["show_repo".to_owned(), "@@a+".to_owned()],
        extra: vec!["--output=streamed_jsonproto".to_owned()],
        ..fixture_probe()
    };
    let argv = session.bazel_tail(&probe);
    for flag in ACTION_FLAGS {
        assert!(!argv.iter().any(|arg| arg == flag), "{flag} in {argv:?}");
    }
    assert!(
        !argv.iter().any(|arg| arg.starts_with("--platforms=")),
        "{argv:?}"
    );
    assert!(
        !argv
            .iter()
            .any(|arg| arg.starts_with("--shell_executable=")),
        "{argv:?}"
    );
    assert!(
        argv.iter().any(|arg| arg == "--noshow_progress"),
        "{argv:?}"
    );
    assert!(argv.ends_with(&["--".to_owned(), "show_repo".to_owned(), "@@a+".to_owned()]));
}

#[test]
fn windows_env_is_empty_off_windows() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-windows-env-");
    let mut session = fixture_session();
    session.root = dir.path().to_path_buf();
    let home = dir.path().join("home");
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(session.windows_env(os, &home, "p"), Vec::new(), "{os:?}");
    }
    let env = session.windows_env(Os::Windows, &home, "p");
    let keys: Vec<&str> = env.iter().take(6).map(|(key, _)| key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "HOME",
            "USERPROFILE",
            "PATH",
            "BAZELISK_HOME",
            "TEMP",
            "TMP"
        ]
    );
    assert!(dir.path().join("tmp").is_dir());
}
