use super::Machine;
use crate::rc::{
    BazelRcColor, BazelRcPolicy, CURRENT, CacheGc, DISK_CACHE_GC_MAX_AGE, DISK_CACHE_GC_MAX_SIZE,
    build_verb_options, configure, current, read_file,
};
use crate::{
    ArgvPolicy, SharedSettingGuards, WORKFLOW_STARTUP_OPTS, WorkflowArgv, build_workflow_argv_with,
    startup_argv_with,
};
use dx_testing::cli::strings;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn a_bazel_test_is_configured_without_the_user_rc() {
    let _guard = dx_testing::serial();
    let home = dx_test_scratch::tempdir("dx-rc-home-");
    fs::write(
        home.path().join(".bazelrc"),
        "build --disk_cache=/planted\n",
    )
    .expect("rc");
    let policy = |bazel_test: &str| {
        BazelRcPolicy::from_env(
            &|name| match name {
                "BAZEL_TEST" => Some(bazel_test.to_owned()),
                "HOME" => Some(home.path().to_string_lossy().into_owned()),
                _ => None,
            },
            &home.path().join("ws"),
            &|path| {
                path.starts_with(home.path())
                    .then(|| read_file(path))
                    .flatten()
            },
        )
    };
    assert_eq!(
        policy("").bazel_disk_cache,
        Some(PathBuf::from("/planted")),
        "the planted rc is read outside a Bazel test"
    );
    configure(policy("1"));
    assert_eq!(CURRENT.get(), Some(&BazelRcPolicy::hermetic()));
    assert_eq!(build_verb_options("build", &[]), <[String; 0]>::default());
}

fn local_policy() -> BazelRcPolicy {
    BazelRcPolicy {
        bazel_disk_cache: Some(PathBuf::from("/c/dx/disk-cache")),
        ci: false,
        gc: CacheGc { disk: true },
        disk_cache: Some("/c/dx/disk-cache".to_owned()),
        download_cache: Ok(None),
        download_space: Ok(None),
        floor_dirs: Vec::new(),
        gc_idle_delay_secs: None,
        profile_dir: None,
        nested_remote_root: None,
        nested_shared: None,
        rc_color: BazelRcColor::NONE,
        rc_lines: Vec::new(),
        read_user_rc: true,
        remote: Ok(None),
        remote_cache_read_only: false,
        repo_contents_cache: Ok(None),
        repo_contents_space: Ok(None),
        sandbox_base: None,
        slot_heap_args: Vec::new(),
        slot_idle_secs: None,
        slot_worker_mb: None,
    }
}

fn unguarded(verb: &str) -> SharedSettingGuards {
    SharedSettingGuards::new("rules_dx", verb, false).expect("guards")
}

#[test]
fn local_startup_argv_drops_the_no_rc_flags() {
    assert_eq!(
        startup_argv_with(&local_policy(), &["--output_base=/o".to_owned()]),
        vec!["bazel".to_owned(), "--output_base=/o".to_owned()]
    );
}

#[test]
fn local_workflow_argv_adds_the_disk_cache_after_the_verb() {
    let argv = build_workflow_argv_with(
        ArgvPolicy {
            rc: &local_policy(),
        },
        WorkflowArgv::new("build", unguarded("build"))
            .with_user_options(&["--disk_cache=".to_owned()])
            .with_required_options(&["--config=dx".to_owned()])
            .with_labels(&["//...".to_owned()]),
    )
    .expect("argv");
    assert_eq!(
        argv,
        vec![
            "bazel",
            "build",
            "--disk_cache=/c/dx/disk-cache",
            "--disk_cache=",
            "--config=dx",
            "//...",
        ]
    );
}

#[test]
fn local_query_argv_gets_no_disk_cache() {
    let argv = build_workflow_argv_with(
        ArgvPolicy {
            rc: &local_policy(),
        },
        WorkflowArgv::new("cquery", unguarded("cquery")).with_labels(&["//...".to_owned()]),
    )
    .expect("argv");
    assert_eq!(argv, vec!["bazel", "cquery", "//..."]);
}

#[test]
fn shutdown_startup_opts_follow_the_policy() {
    assert_eq!(current().startup_opts(), WORKFLOW_STARTUP_OPTS);
    assert_eq!(local_policy().startup_opts(), <[&str; 0]>::default());
}

#[test]
fn the_vendored_preset_carries_the_disk_cache_gc_limits() {
    let preset = dx_preset::render(dx_preset::DEFAULT_REPO);
    for flag in [
        format!("common --disk_cache_gc_max_age={DISK_CACHE_GC_MAX_AGE}\n"),
        format!("common --disk_cache_gc_max_size={DISK_CACHE_GC_MAX_SIZE}\n"),
    ] {
        assert!(preset.contains(&flag), "{flag}");
    }
}

#[test]
fn the_vendored_preset_bounds_the_repository_cache() {
    let preset = dx_preset::render(dx_preset::DEFAULT_REPO);
    let file = dx_preset::PRESET_FILE;
    let machine = Machine::local()
        .file("/ws/.bazelrc", &format!("import %workspace%/{file}\n"))
        .file(&format!("/ws/{file}"), &preset);
    let lines = dx_rc::load_rc(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        true,
        &[],
    );
    let options = dx_rc::effective_options(&lines, "build", &[]);
    for flag in [
        "--experimental_repository_cache_gc_max_size=30G",
        "--experimental_repository_cache_gc_max_age=30d",
    ] {
        assert!(options.iter().any(|option| option == flag), "{flag}");
    }
}

#[test]
fn the_preset_remote_cache_defaults_yield_to_the_home_rc() {
    let preset = dx_preset::render(dx_preset::DEFAULT_REPO);
    let preset_value = |name: &str| {
        let prefix = format!("common {name}=");
        dx_preset::rendered_flag_lines(&preset)
            .iter()
            .find_map(|line| line.strip_prefix(&prefix).map(str::to_owned))
    };
    let timeout = preset_value("--remote_timeout").expect("preset remote_timeout");
    let file = dx_preset::PRESET_FILE;
    let cases: [(&str, &[&str], &str, &str); 5] = [
        ("", &[], timeout.as_str(), "--remote_cache_compression"),
        (
            "",
            &["--config=ci"],
            timeout.as_str(),
            "--remote_cache_compression",
        ),
        (
            "common --remote_timeout=10m\n",
            &[],
            "10m",
            "--remote_cache_compression",
        ),
        (
            "build --remote_timeout=5m\n",
            &["--config=ci"],
            "5m",
            "--remote_cache_compression",
        ),
        (
            "common --noremote_cache_compression\n",
            &[],
            timeout.as_str(),
            "--noremote_cache_compression",
        ),
    ];
    for (home, args, want_timeout, want_compression) in cases {
        let machine = Machine::local()
            .file("/ws/.bazelrc", &format!("import %workspace%/{file}\n"))
            .file(&format!("/ws/{file}"), &preset)
            .file("/home/u/.bazelrc", home);
        let lines = dx_rc::load_rc(
            &|name| machine.env.get(name).cloned(),
            Path::new("/ws"),
            &|path| machine.files.get(path).cloned(),
            true,
            &[],
        );
        let options = dx_rc::effective_options(&lines, "build", &strings(args));
        let last = |names: &[&str]| {
            options
                .iter()
                .rev()
                .find(|option| names.iter().any(|name| dx_rc::sets_flag(option, name)))
                .cloned()
        };
        assert_eq!(
            last(&["--remote_timeout"]),
            Some(format!("--remote_timeout={want_timeout}")),
            "{home:?} {args:?}"
        );
        assert_eq!(
            last(&["--remote_cache_compression", "--noremote_cache_compression"]),
            Some(want_compression.to_owned()),
            "{home:?} {args:?}"
        );
    }
}

#[test]
fn profile_dir_gives_each_build_call_its_own_trace_and_execution_log() {
    let policy = Machine::local().env("DX_PROFILE_DIR", "/traces").policy();
    let traces: Vec<String> = ["build", "test"]
        .iter()
        .flat_map(|verb| policy.verb_options(verb, &[]))
        .filter_map(|option| option.strip_prefix("--profile=").map(str::to_owned))
        .collect();
    assert_eq!(traces.len(), 2, "{traces:?}");
    assert_ne!(traces[0], traces[1]);
    for (trace, verb) in traces.iter().zip(["build", "test"]) {
        let trace_path = Path::new(trace);
        assert_eq!(trace_path.parent(), policy.profile_dir.as_deref());
        let name = trace_path
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or_default();
        assert!(name.ends_with(&format!("-{verb}.json.gz")), "{name}");
    }
    for verb in ["build", "test"] {
        let options = policy.verb_options(verb, &[]);
        let value = |flag: &str, suffix: &str| {
            options
                .iter()
                .find_map(|option| option.strip_prefix(flag)?.strip_suffix(suffix))
                .map(str::to_owned)
        };
        let trace = value("--profile=", ".json.gz");
        let log = value("--execution_log_compact_file=", ".execlog.zst");
        assert_ne!(trace, None, "{options:?}");
        assert_eq!(log, trace, "{options:?}");
    }
    for log in [
        "--execution_log_compact_file=/mine.zst",
        "--execution_log_json_file=/mine.json",
        "--execution_log_binary_file=/mine.bin",
    ] {
        let user = ["--profile=/mine.json".to_owned(), log.to_owned()];
        let options = policy.verb_options("build", &user);
        assert!(!options.iter().any(|option| option.starts_with("--profile")));
        assert!(
            !options
                .iter()
                .any(|option| option.starts_with("--execution_log")),
            "{log}: {options:?}"
        );
    }
    assert_eq!(policy.verb_options("query", &[]), <[String; 0]>::default());
    assert_eq!(Machine::local().policy().profile_dir, None);
}

fn profiled_execution_logs(rc: &str, verb: &str, user: &[String]) -> Vec<String> {
    Machine::local()
        .env("DX_PROFILE_DIR", "/traces")
        .file("/ws/.bazelrc", rc)
        .policy()
        .verb_options(verb, user)
        .into_iter()
        .filter(|option| option.starts_with("--execution_log"))
        .collect()
}

#[test]
fn profile_dir_leaves_the_execution_log_to_a_bazelrc_that_sets_one() {
    let unset = <[String; 0]>::default();
    let always = "build --execution_log_json_file=/rc.json\n";
    assert_eq!(profiled_execution_logs(always, "build", &[]), unset);
    assert_eq!(profiled_execution_logs(always, "test", &[]), unset);
    let mine = "build:mine --execution_log_binary_file=/rc.bin\n";
    let own = profiled_execution_logs(mine, "build", &[]);
    assert_eq!(own.len(), 1, "{own:?}");
    assert_eq!(
        profiled_execution_logs(mine, "build", &["--config=mine".to_owned()]),
        unset
    );
}

#[test]
fn ensure_profile_dir_creates_the_directory_or_reports_why_not() {
    let scratch = dx_test_scratch::tempdir("dx-rc-profile-");
    let nested = scratch.path().join("a").join("b");
    let policy = BazelRcPolicy {
        profile_dir: Some(nested.clone()),
        ..BazelRcPolicy::hermetic()
    };
    assert_eq!(policy.ensure_profile_dir(), Ok(()));
    assert!(nested.is_dir());
    let file = scratch.path().join("file");
    fs::write(&file, "").unwrap();
    let blocked = BazelRcPolicy {
        profile_dir: Some(file.join("sub")),
        ..BazelRcPolicy::hermetic()
    };
    let error = blocked.ensure_profile_dir().unwrap_err();
    assert!(
        error.starts_with("cannot create DX_PROFILE_DIR directory "),
        "{error}"
    );
    assert_eq!(BazelRcPolicy::hermetic().ensure_profile_dir(), Ok(()));
}
