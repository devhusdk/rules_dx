use super::*;

use std::collections::HashMap;

use crate::remote_cache;
use crate::{
    ArgvPolicy, SharedSettingGuards, WorkflowArgv, build_workflow_argv_with, startup_argv_with,
};
use std::env::consts::OS;
use std::ffi::OsStr;
use std::thread;

#[cfg(windows)]
const SYSTEM_RC: &str = "/programdata/bazel.bazelrc";
#[cfg(not(windows))]
const SYSTEM_RC: &str = "/etc/bazel.bazelrc";

const GIB: u64 = 1 << 30;

const LANE: slot_pool::Lane = slot_pool::Lane::new(300, slot_pool::BYTES_PER_SLOT);
const SLOT_MEMORY: Option<u64> = Some(64u64 << 30u32);

const SHARE_4: LocalShare = LocalShare {
    cpus: 4,
    memory_mb: 8192,
};

struct Machine {
    env: HashMap<&'static str, String>,
    files: HashMap<PathBuf, String>,
}

impl Machine {
    fn policy(&self) -> BazelRcPolicy {
        let mut policy = BazelRcPolicy::from_env(
            &|name| self.env.get(name).cloned(),
            Path::new("/ws"),
            &|path| self.files.get(path).cloned(),
        );
        policy.sandbox_base = None;
        policy
    }

    fn env(mut self, name: &'static str, value: &str) -> Self {
        drop(self.env.insert(name, value.to_owned()));
        self
    }

    fn file(mut self, path: &str, text: &str) -> Self {
        drop(self.files.insert(PathBuf::from(path), text.to_owned()));
        self
    }
    fn local() -> Self {
        let mut env = HashMap::new();
        drop(env.insert("HOME", "/home/u".to_owned()));
        drop(env.insert("XDG_CACHE_HOME", "/xdg".to_owned()));
        drop(env.insert("ProgramData", "/programdata".to_owned()));
        Self {
            env,
            files: HashMap::new(),
        }
    }
}

fn local_cache() -> String {
    default_disk_cache(Path::new("/xdg"))
        .to_string_lossy()
        .into_owned()
}

fn gc_pair() -> [String; 2] {
    [
        format!("--experimental_disk_cache_gc_max_size={DISK_CACHE_GC_MAX_SIZE}"),
        format!("--experimental_disk_cache_gc_max_age={DISK_CACHE_GC_MAX_AGE}"),
    ]
}

fn cache_and_gc() -> Vec<String> {
    let mut options = vec![format!("--disk_cache={}", local_cache())];
    options.extend(gc_pair());
    options
}

#[test]
fn ci_reads_user_rc_but_adds_no_cache() {
    let policy = Machine::local().env("CI", "true").policy();
    assert!(policy.read_user_rc);
    assert_eq!(policy.startup_opts(), <[&str; 0]>::default());
    assert_eq!(policy.disk_cache, None);
    assert_eq!(policy.bazel_disk_cache, None);
    assert!(!policy.gc.disk);
    assert_eq!(policy.gc_idle_delay_secs, None);
}

#[test]
fn ci_reads_the_setup_bazel_rc_without_adding_a_cache_flag() {
    let policy = Machine::local()
        .env("CI", "true")
        .file(
            "/home/u/.bazelrc",
            "startup --output_base=/h/.bazel\nbuild --disk_cache=/c\n",
        )
        .policy();
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/c")));
    assert_eq!(
        policy.verb_options("build", None, &[]),
        <[String; 0]>::default()
    );
}

#[test]
fn bazel_test_keeps_bazel_hermetic() {
    let policy = Machine::local().env("BAZEL_TEST", "1").policy();
    assert_eq!(policy, BazelRcPolicy::hermetic());
}

#[test]
fn ci_spellings_add_no_cache() {
    for ci in ["1", "yes", "TRUE"] {
        let policy = Machine::local()
            .env("CI", ci)
            .env("BAZEL_TEST", "")
            .policy();
        assert!(policy.read_user_rc, "CI={ci}");
        assert_eq!(policy.disk_cache, None, "CI={ci}");
    }
}

#[test]
fn ci_false_and_zero_stay_local() {
    for ci in ["0", "false", ""] {
        let policy = Machine::local()
            .env("CI", ci)
            .env("BAZEL_TEST", "")
            .policy();
        assert!(policy.read_user_rc, "CI={ci:?}");
        assert_eq!(policy.disk_cache, Some(local_cache()), "CI={ci:?}");
    }
}

#[test]
fn local_reads_user_rc_and_shares_the_disk_cache() {
    let policy = Machine::local().policy();
    assert!(policy.read_user_rc);
    assert_eq!(policy.startup_opts(), <[&str; 0]>::default());
    assert_eq!(policy.disk_cache, Some(local_cache()));
    assert!(policy.gc.disk);
    assert_eq!(policy.gc_idle_delay_secs, None);
    assert_eq!(policy.verb_options("test", None, &[]), cache_and_gc());
}

#[test]
fn disk_cache_only_follows_build_verbs() {
    let policy = Machine::local().policy();
    for verb in ["build", "test", "coverage", "run"] {
        assert_eq!(
            policy.verb_options(verb, None, &[]),
            cache_and_gc(),
            "{verb}"
        );
    }
    for verb in ["query", "cquery", "aquery", "info", "shutdown"] {
        assert!(policy.verb_options(verb, None, &[]).is_empty(), "{verb}");
    }
}

#[test]
fn any_rc_disk_cache_setting_skips_the_default() {
    let cases = [
        ("/ws/.bazelrc", "build --disk_cache=/d\n", Some("/d")),
        ("/ws/.bazelrc", "build:remote --disk_cache=\n", None),
        ("/ws/.bazelrc", "common --nodisk_cache\n", None),
        (
            "/ws/.bazelrc",
            "build \"--disk_cache=/d d\"\n",
            Some("/d d"),
        ),
        (
            "/home/u/.bazelrc",
            "common --disk_cache=~/c\n",
            Some("/home/u/c"),
        ),
        (SYSTEM_RC, "build --disk_cache=/c\n", Some("/c")),
        ("/ws/.bazelrc", "test --disk_cache=/t\n", None),
    ];
    for (path, text, resolved) in cases {
        let policy = Machine::local().file(path, text).policy();
        assert!(policy.read_user_rc, "{path}: {text}");
        assert_eq!(policy.disk_cache, None, "{path}: {text}");
        assert_eq!(
            policy.bazel_disk_cache,
            resolved.map(PathBuf::from),
            "{path}: {text}"
        );
    }
}

fn resolved(machine: &Machine) -> Option<PathBuf> {
    machine.policy().bazel_disk_cache
}

#[test]
fn disk_cache_precedence_follows_bazel_read_order() {
    let all = Machine::local()
        .file(SYSTEM_RC, "build --disk_cache=/sys\n")
        .file("/ws/.bazelrc", "build --disk_cache=/ws-cache\n")
        .file("/home/u/.bazelrc", "build --disk_cache=/home\n");
    assert_eq!(resolved(&all), Some(PathBuf::from("/home")));
    let ws = Machine::local()
        .file(SYSTEM_RC, "build --disk_cache=/sys\n")
        .file("/ws/.bazelrc", "build --disk_cache=/ws-cache\n");
    assert_eq!(resolved(&ws), Some(PathBuf::from("/ws-cache")));
    let build_over_common = Machine::local()
        .file(SYSTEM_RC, "build --disk_cache=/sys\n")
        .file("/home/u/.bazelrc", "common --disk_cache=/home\n");
    assert_eq!(resolved(&build_over_common), Some(PathBuf::from("/sys")));
    let last_line = Machine::local().file(
        "/ws/.bazelrc",
        "build --disk_cache=/one\nbuild --disk_cache=/two\n",
    );
    assert_eq!(resolved(&last_line), Some(PathBuf::from("/two")));
}

#[test]
fn disk_cache_forms_and_config_groups_resolve() {
    let split = Machine::local().file("/ws/.bazelrc", "build --disk_cache /x\n");
    assert_eq!(resolved(&split), Some(PathBuf::from("/x")));
    for value in ["c", "%workspace%/c"] {
        let machine =
            Machine::local().file("/ws/.bazelrc", &format!("build --disk_cache={value}\n"));
        assert_eq!(resolved(&machine), Some(PathBuf::from("/ws/c")), "{value}");
    }
    let config = Machine::local().file(
        "/ws/.bazelrc",
        "build:ci --disk_cache=/x\ncommon --disk_cache=/y\n",
    );
    assert_eq!(resolved(&config), Some(PathBuf::from("/y")));
}

#[test]
fn no_rc_setting_reports_the_dx_default() {
    let policy = Machine::local().policy();
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from(local_cache())));
    assert_eq!(BazelRcPolicy::hermetic().bazel_disk_cache, None);
}

#[test]
fn imported_rc_disk_cache_skips_the_default() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file("/ws/user.bazelrc", "import /home/u/shared.bazelrc\n")
        .file("/home/u/shared.bazelrc", "build --disk_cache=/shared\n")
        .policy();
    assert_eq!(policy.disk_cache, None);
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/shared")));
}

#[test]
fn relative_import_resolves_under_the_workspace() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "import \"tools/ci.bazelrc\"\n")
        .file("/ws/tools/ci.bazelrc", "build --disk_cache=/c\n")
        .policy();
    assert_eq!(policy.disk_cache, None);
}

#[test]
fn comments_and_other_flags_keep_the_default() {
    let policy = Machine::local()
        .file(
            "/ws/.bazelrc",
            "# build --disk_cache=/old\nbuild --remote_cache=grpc://c\ntry-import %workspace%/missing.bazelrc\n",
        )
        .policy();
    assert_eq!(policy.disk_cache, Some(local_cache()));
}

#[test]
fn import_cycle_terminates() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "import %workspace%/a.bazelrc\n")
        .file("/ws/a.bazelrc", "import %workspace%/b.bazelrc\n")
        .file(
            "/ws/b.bazelrc",
            "import %workspace%/a.bazelrc\nimport /ws/.bazelrc\n",
        )
        .policy();
    assert_eq!(policy.disk_cache, Some(local_cache()));
}

#[test]
fn deep_import_chain_stops_at_the_depth_cap() {
    let mut machine = Machine::local().file("/ws/.bazelrc", "import /ws/0.bazelrc\n");
    for index in 0..=MAX_IMPORT_DEPTH {
        let path = format!("/ws/{index}.bazelrc");
        let next = format!("import /ws/{}.bazelrc\n", index + 1);
        machine = machine.file(&path, &next);
    }
    let last = format!("/ws/{}.bazelrc", MAX_IMPORT_DEPTH + 1);
    machine = machine.file(&last, "build --disk_cache=/deep\n");
    assert_eq!(machine.policy().disk_cache, Some(local_cache()));
}

#[test]
fn user_cache_dir_prefers_xdg_then_home_then_localappdata() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|entry| entry.0 == name)
                .map(|entry| (*entry.1).to_owned())
        }
    };
    assert_eq!(
        user_cache_dir(&env(&[("XDG_CACHE_HOME", "/x"), ("HOME", "/h")])),
        Some(PathBuf::from("/x"))
    );
    assert_eq!(
        user_cache_dir(&env(&[("XDG_CACHE_HOME", ""), ("HOME", "/h")])),
        Some(PathBuf::from("/h").join(".cache"))
    );
    assert_eq!(
        user_cache_dir(&env(&[("LOCALAPPDATA", "C:/L")])),
        Some(PathBuf::from("C:/L"))
    );
    assert_eq!(user_cache_dir(&env(&[])), None);
    assert_eq!(
        default_disk_cache(Path::new("/c")),
        PathBuf::from("/c").join("dx").join("disk-cache")
    );
}

#[test]
fn user_cache_dir_ignores_relative_xdg() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|entry| entry.0 == name)
                .map(|entry| (*entry.1).to_owned())
        }
    };
    let relative: [&'static [(&'static str, &'static str)]; 3] = [
        &[("XDG_CACHE_HOME", "rel"), ("HOME", "/h")],
        &[("XDG_CACHE_HOME", ".cache"), ("HOME", "/h")],
        &[("XDG_CACHE_HOME", "./x"), ("HOME", "/h")],
    ];
    for pairs in relative {
        assert_eq!(
            user_cache_dir(&env(pairs)),
            Some(PathBuf::from("/h").join(".cache")),
            "{pairs:?}"
        );
    }
    assert_eq!(
        user_cache_dir(&env(&[("XDG_CACHE_HOME", "rel"), ("LOCALAPPDATA", "C:/L")])),
        Some(PathBuf::from("C:/L"))
    );
}

#[test]
fn no_cache_dir_means_no_disk_cache() {
    let policy = BazelRcPolicy::from_env(&|_| None, Path::new("/ws"), &|_| None);
    assert!(policy.read_user_rc);
    assert_eq!(policy.disk_cache, None);
}

#[test]
fn configure_real_under_bazel_test_stays_hermetic() {
    let _guard = SHARE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    configure_real(Path::new("/nonexistent-dx-workspace"));
    assert_eq!(current(), &BazelRcPolicy::hermetic());
    assert_eq!(build_verb_options("build", &[]), <[String; 0]>::default());
}

fn local_policy() -> BazelRcPolicy {
    BazelRcPolicy {
        bazel_disk_cache: Some(PathBuf::from("/c/dx/disk-cache")),
        gc: CacheGc { disk: true },
        disk_cache: Some("/c/dx/disk-cache".to_owned()),
        gc_idle_delay_secs: None,
        local_cpu: VerbMask::ALL,
        local_memory: VerbMask::ALL,
        profile_dir: None,
        nested_shared: None,
        rc_color: BazelRcColor::NONE,
        rc_lines: Vec::new(),
        read_user_rc: true,
        remote: None,
        remote_cache_read_only: false,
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
            share: None,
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
            share: Some(&SHARE_4),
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

fn local_cache_flags() -> Vec<String> {
    [
        vec!["--disk_cache=/c/dx/disk-cache".to_owned()],
        gc_pair().to_vec(),
    ]
    .concat()
}

fn workflow(
    policy: &BazelRcPolicy,
    share: Option<&LocalShare>,
    verb: &str,
    user: &[&str],
) -> Vec<String> {
    let owned_user: Vec<String> = user.iter().map(|arg| (*arg).to_owned()).collect();
    build_workflow_argv_with(
        ArgvPolicy { rc: policy, share },
        WorkflowArgv::new(verb, unguarded(verb))
            .with_user_options(&owned_user)
            .with_required_options(&["--config=dx".to_owned()])
            .with_labels(&["//...".to_owned()]),
    )
    .expect("argv")
}

#[test]
fn a_share_adds_local_resources_after_the_disk_cache() {
    for verb in ["build", "test", "coverage", "run"] {
        assert_eq!(
            workflow(&local_policy(), Some(&SHARE_4), verb, &[]),
            [
                vec!["bazel".to_owned(), verb.to_owned()],
                local_cache_flags(),
                strings(&[
                    "--local_resources=cpu=4",
                    "--local_resources=memory=8192",
                    "--config=dx",
                    "//...",
                ]),
            ]
            .concat(),
            "{verb}"
        );
    }
    for verb in ["query", "info"] {
        assert_eq!(
            workflow(&local_policy(), Some(&SHARE_4), verb, &[]),
            vec!["bazel", verb, "--config=dx", "//..."],
            "{verb}"
        );
    }
}

#[test]
fn no_share_adds_no_local_resources() {
    assert_eq!(
        workflow(&local_policy(), None, "build", &[]),
        [
            strings(&["bazel", "build"]),
            local_cache_flags(),
            strings(&["--config=dx", "//..."]),
        ]
        .concat()
    );
}

#[test]
fn hermetic_caps_local_resources_only_with_a_share() {
    let hermetic = BazelRcPolicy::hermetic();
    assert_eq!(
        hermetic.verb_options("build", None, &[]),
        <[String; 0]>::default()
    );
    assert_eq!(
        hermetic.verb_options("build", Some(&SHARE_4), &[]),
        vec![
            "--local_resources=cpu=4".to_owned(),
            "--local_resources=memory=8192".to_owned()
        ]
    );
    assert!(!hermetic.gc.disk);
    assert_eq!(hermetic.gc_idle_delay_secs, None);
    let ci = Machine::local().env("CI", "true").policy();
    assert!(ci.local_cpu == VerbMask::ALL && ci.local_memory == VerbMask::ALL);
}

fn resources(policy: &BazelRcPolicy) -> (bool, bool) {
    (
        policy.local_cpu.contains("build"),
        policy.local_memory.contains("build"),
    )
}

#[test]
fn an_rc_resource_suppresses_only_that_resource() {
    let cases = [
        ("common --local_resources=cpu=4\n", (false, true)),
        ("build --local_resources=memory=4096\n", (true, false)),
        (
            "build --local_resources memory=HOST_RAM*.3\n",
            (true, false),
        ),
        (
            "build \"--local_resources=cpu=HOST_CPUS-2\"\n",
            (false, true),
        ),
        ("build --local_cpu_resources=6\n", (true, true)),
        ("build --local_ram_resources=HOST_RAM*.4\n", (true, true)),
    ];
    for (text, want) in cases {
        let policy = Machine::local().file("/home/u/.bazelrc", text).policy();
        assert_eq!(resources(&policy), want, "{text}");
        assert_eq!(policy.disk_cache, Some(local_cache()), "{text}");
    }
    let policy = Machine::local()
        .file("/ws/.bazelrc", "common --local_resources=cpu=4\n")
        .policy();
    assert_eq!(
        policy.verb_options("build", Some(&SHARE_4), &[]),
        [
            cache_and_gc(),
            vec!["--local_resources=memory=8192".to_owned()]
        ]
        .concat()
    );
}

#[test]
fn preset_values_and_custom_resources_suppress_nothing() {
    let policy = Machine::local()
        .file(
            "/ws/.bazelrc",
            "common --local_resources=memory=HOST_RAM*.25\ncommon --local_resources=cpu=HOST_CPUS*.75\ncommon --local_resources=nested_bazel=2\n# common --local_resources=cpu=1\n",
        )
        .policy();
    assert_eq!(resources(&policy), (true, true));
}

#[test]
fn imported_rc_resources_are_honored() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file("/ws/user.bazelrc", "import /home/u/shared.bazelrc\n")
        .file(
            "/home/u/shared.bazelrc",
            "build --local_resources=memory=2048\n",
        )
        .policy();
    assert_eq!(resources(&policy), (true, false));
}

#[test]
fn a_user_resource_after_the_separator_suppresses_only_that_resource() {
    assert_eq!(
        workflow(
            &local_policy(),
            Some(&SHARE_4),
            "test",
            &["--local_resources=memory=1000"]
        ),
        [
            strings(&["bazel", "test"]),
            local_cache_flags(),
            strings(&[
                "--local_resources=cpu=4",
                "--local_resources=memory=1000",
                "--config=dx",
                "//...",
            ]),
        ]
        .concat()
    );
}

#[test]
fn the_vendored_preset_suppresses_nothing() {
    let preset = dx_preset::render(dx_preset::DEFAULT_REPO);
    for value in PRESET_LOCAL_RESOURCES {
        assert!(
            preset.contains(&format!("common --local_resources={value}\n")),
            "{value}"
        );
    }
    for flag in [
        format!("common --experimental_disk_cache_gc_max_age={DISK_CACHE_GC_MAX_AGE}\n"),
        format!("common --experimental_disk_cache_gc_max_size={DISK_CACHE_GC_MAX_SIZE}\n"),
    ] {
        assert!(preset.contains(&flag), "{flag}");
    }
    let file = dx_preset::PRESET_FILE;
    let policy = Machine::local()
        .file("/ws/.bazelrc", &format!("import %workspace%/{file}\n"))
        .file(&format!("/ws/{file}"), &preset)
        .policy();
    assert_eq!(resources(&policy), (true, true), "{file}");
}

#[test]
fn the_vendored_preset_bounds_the_repository_cache() {
    let preset = dx_preset::render(dx_preset::DEFAULT_REPO);
    let file = dx_preset::PRESET_FILE;
    let machine = Machine::local()
        .file("/ws/.bazelrc", &format!("import %workspace%/{file}\n"))
        .file(&format!("/ws/{file}"), &preset);
    let lines = sections::load_rc(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        true,
        &[],
    );
    let options = sections::effective_options(&lines, "build", &[]);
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
        let lines = sections::load_rc(
            &|name| machine.env.get(name).cloned(),
            Path::new("/ws"),
            &|path| machine.files.get(path).cloned(),
            true,
            &[],
        );
        let options = sections::effective_options(&lines, "build", &strings(args));
        let last = |names: &[&str]| {
            options
                .iter()
                .rev()
                .find(|option| names.iter().any(|name| sets_flag(option, name)))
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
fn a_share_round_trips_through_its_env_value() {
    assert_eq!(SHARE_4.to_env(), "cpu=4,memory=8192");
    assert_eq!(LocalShare::parse("cpu=4,memory=8192"), Some(SHARE_4));
    for bad in [
        "",
        "cpu=4",
        "cpu=x,memory=1",
        "memory=1,cpu=4",
        "cpu=0,memory=1",
        "cpu=1,memory=-1",
    ] {
        assert_eq!(LocalShare::parse(bad), None, "{bad}");
    }
}

#[test]
fn the_process_share_clears_only_its_own_value() {
    let _guard = SHARE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    set_share(Some(SHARE_4));
    assert_eq!(share(), Some(SHARE_4));
    clear_share(&LocalShare {
        cpus: 2,
        memory_mb: 1,
    });
    assert_eq!(share(), Some(SHARE_4));
    clear_share(&SHARE_4);
    assert_eq!(share(), None);
}

#[test]
fn a_live_share_source_is_read_on_every_call() {
    use core::sync::atomic::{AtomicU64, Ordering};
    let _guard = SHARE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let cpus = Arc::new(AtomicU64::new(8));
    let seen = Arc::clone(&cpus);
    let token = set_share_source(move || LocalShare {
        cpus: seen.load(Ordering::SeqCst),
        memory_mb: 100,
    });
    assert_eq!(share().map(|local| local.cpus), Some(8));
    let first = build_verb_options("build", &[]).join(" ");
    cpus.store(3, Ordering::SeqCst);
    assert_eq!(share().map(|local| local.cpus), Some(3));
    let second = build_verb_options("build", &[]).join(" ");
    assert!(first.contains("cpu=8"), "{first}");
    assert!(second.contains("cpu=3"), "{second}");
    let newer = set_share_source(|| SHARE_4);
    clear_share_source(token);
    assert_eq!(share(), Some(SHARE_4));
    set_share(Some(LocalShare {
        cpus: 2,
        memory_mb: 1,
    }));
    clear_share_source(newer);
    assert_eq!(share().map(|local| local.cpus), Some(2));
    set_share(None);
    assert_eq!(share(), None);
    let live = set_share_source(|| SHARE_4);
    assert_eq!(share(), Some(SHARE_4));
    clear_share_source(live);
    assert_eq!(share(), None);
}

#[test]
fn a_poisoned_share_lock_is_left_alone() {
    let _guard = SHARE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    set_share(Some(SHARE_4));
    drop(
        thread::spawn(|| {
            let _held = SHARE.write().expect("lock");
            panic!("poison the share lock");
        })
        .join(),
    );
    assert!(SHARE.is_poisoned());
    set_share(None);
    clear_share(&SHARE_4);
    clear_share_source(set_share_source(|| SHARE_4));
    assert_eq!(share(), None);
    SHARE.clear_poison();
    assert_eq!(share(), Some(SHARE_4));
    set_share(None);
}

fn idle_delay(secs: u64) -> String {
    format!("--experimental_disk_cache_gc_idle_delay={secs}s")
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn the_gc_pair_follows_only_build_verbs_and_never_hermetic_runs() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    for verb in ["query", "cquery", "info", "shutdown"] {
        assert!(policy.verb_options(verb, None, &[]).is_empty(), "{verb}");
    }
    let hermetic_policy = Machine::local()
        .env("BAZEL_TEST", "1")
        .file("/ws/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    assert_eq!(hermetic_policy, BazelRcPolicy::hermetic());
    assert_eq!(
        hermetic_policy.verb_options("build", None, &[]),
        <[String; 0]>::default()
    );
    let ci = Machine::local()
        .env("CI", "true")
        .file("/ws/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    assert_ne!(ci, BazelRcPolicy::hermetic());
    assert_eq!(
        ci.verb_options("build", None, &[]),
        <[String; 0]>::default()
    );
}

#[test]
fn any_rc_gc_bound_drops_the_pair_and_keeps_the_cache() {
    let cases = [
        (
            "/ws/.bazelrc",
            "common --experimental_disk_cache_gc_max_size=40G\n",
        ),
        (
            "/ws/.bazelrc",
            "build:x --experimental_disk_cache_gc_max_age=3d\n",
        ),
        (
            "/ws/.bazelrc",
            "build \"--experimental_disk_cache_gc_max_age=3d\"\n",
        ),
        (
            "/ws/.bazelrc",
            "build --experimental_disk_cache_gc_max_size 40G\n",
        ),
        (
            "/home/u/.bazelrc",
            "common --experimental_disk_cache_gc_max_size=1G\n",
        ),
        (
            SYSTEM_RC,
            "common --experimental_disk_cache_gc_max_age=1d\n",
        ),
    ];
    for (path, text) in cases {
        let policy = Machine::local().file(path, text).policy();
        assert_eq!(policy.disk_cache, Some(local_cache()), "{path}: {text}");
        assert!(!policy.gc.disk, "{path}: {text}");
        assert_eq!(
            policy.verb_options("build", None, &[]),
            vec![format!("--disk_cache={}", local_cache())],
            "{path}: {text}"
        );
    }
    let imported = Machine::local()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file(
            "/ws/user.bazelrc",
            "common --experimental_disk_cache_gc_max_size=5G\n",
        )
        .policy();
    assert!(!imported.gc.disk);
}

#[test]
fn a_longer_flag_with_the_same_prefix_keeps_the_pair() {
    let policy = Machine::local()
        .file(
            "/ws/.bazelrc",
            "common --experimental_disk_cache_gc_max_size_extra=1\n# common --experimental_disk_cache_gc_max_age=1d\n",
        )
        .policy();
    assert!(policy.gc.disk);
}

#[test]
fn an_rc_disk_cache_drops_the_cache_and_the_pair() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "build --disk_cache=/d\n")
        .policy();
    assert_eq!(policy.disk_cache, None);
    assert!(!policy.gc.disk);
    assert_eq!(
        policy.verb_options("build", None, &[]),
        <[String; 0]>::default()
    );
}

#[test]
fn user_gc_or_cache_args_drop_the_pair() {
    let policy = Machine::local().policy();
    let cache = format!("--disk_cache={}", local_cache());
    for user in [
        &["--experimental_disk_cache_gc_max_size=40G"][..],
        &["--experimental_disk_cache_gc_max_age", "1d"],
        &["--disk_cache=/x"],
        &["--disk_cache", "/x"],
    ] {
        assert_eq!(
            policy.verb_options("build", None, &strings(user)),
            vec![cache.clone()],
            "{user:?}"
        );
    }
    assert_eq!(
        policy.verb_options("build", None, &strings(&["--config=dx"])),
        cache_and_gc()
    );
}

#[test]
fn a_short_max_idle_secs_adds_an_idle_delay_under_it() {
    let policy = Machine::local()
        .file("/home/u/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    assert_eq!(policy.gc_idle_delay_secs, Some(30));
    assert_eq!(
        policy.verb_options("build", None, &[]),
        [cache_and_gc(), vec![idle_delay(30)]].concat()
    );
    let own = Machine::local()
        .file(
            "/home/u/.bazelrc",
            "startup --max_idle_secs 90\ncommon --disk_cache=~/c\ncommon --experimental_disk_cache_gc_max_size=20G\n",
        )
        .policy();
    assert_eq!(own.disk_cache, None);
    assert_eq!(own.verb_options("test", None, &[]), vec![idle_delay(30)]);
    for (text, want) in [
        ("startup --max_idle_secs=900\n", None),
        ("startup --max_idle_secs=899\n", Some(299)),
        ("startup --max_idle_secs=0\n", None),
        ("startup --max_idle_secs=2\n", Some(1)),
        ("startup --max_idle_secs=x\n", None),
        ("# startup --max_idle_secs=90\n", None),
        ("build --max_idle_secs=90\n", None),
    ] {
        let text_policy = Machine::local().file("/ws/.bazelrc", text).policy();
        assert_eq!(text_policy.gc_idle_delay_secs, want, "{text}");
    }
}

#[test]
fn the_smallest_max_idle_secs_across_rc_files_wins() {
    let policy = Machine::local()
        .file(
            "/ws/.bazelrc",
            "startup --max_idle_secs=300\nimport /ws/a.bazelrc\n",
        )
        .file("/ws/a.bazelrc", "startup --max_idle_secs=90\n")
        .file("/home/u/.bazelrc", "startup --max_idle_secs=600\n")
        .policy();
    assert_eq!(policy.gc_idle_delay_secs, Some(30));
}

#[test]
fn a_set_idle_delay_drops_the_dx_delay() {
    let policy = Machine::local()
        .file(
            "/home/u/.bazelrc",
            "startup --max_idle_secs=90\ncommon --experimental_disk_cache_gc_idle_delay=10s\n",
        )
        .policy();
    assert_eq!(policy.gc_idle_delay_secs, None);
    let home_policy = Machine::local()
        .file("/home/u/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    for user in [
        &["--experimental_disk_cache_gc_idle_delay=1m"][..],
        &["--experimental_disk_cache_gc_idle_delay", "1m"],
    ] {
        assert_eq!(
            home_policy.verb_options("build", None, &strings(user)),
            cache_and_gc(),
            "{user:?}"
        );
    }
}

#[test]
fn the_idle_scan_survives_cycles_and_the_depth_cap() {
    let cycle = Machine::local()
        .file(
            "/ws/.bazelrc",
            "import %workspace%/a.bazelrc\nstartup --max_idle_secs=60\n",
        )
        .file("/ws/a.bazelrc", "import /ws/.bazelrc\n")
        .policy();
    assert_eq!(cycle.gc_idle_delay_secs, Some(20));
    let mut machine = Machine::local().file("/ws/.bazelrc", "import /ws/0.bazelrc\n");
    for index in 0..=MAX_IMPORT_DEPTH {
        let path = format!("/ws/{index}.bazelrc");
        let next = format!("import /ws/{}.bazelrc\n", index + 1);
        machine = machine.file(&path, &next);
    }
    let last = format!("/ws/{}.bazelrc", MAX_IMPORT_DEPTH + 1);
    machine = machine.file(&last, "startup --max_idle_secs=90\n");
    assert_eq!(machine.policy().gc_idle_delay_secs, None);
}

fn repo_caches(machine: &Machine, startup: &[&str]) -> Vec<PathBuf> {
    repository_caches(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        &strings(startup),
    )
}

fn user_default(base: &str) -> PathBuf {
    PathBuf::from(base).join("_bazel_me/cache/repos/v1")
}

#[test]
fn repository_cache_flags_come_first_in_read_order() {
    let machine = Machine::local()
        .file(
            "/ws/.bazelrc",
            "build --repository_cache=/a\ncommon:ci --repository_cache /b\nimport %workspace%/more.rc",
        )
        .file("/ws/more.rc", "fetch --repository_cache=%workspace%/c")
        .file("/home/u/.bazelrc", "common --repository_cache=~/d");
    assert_eq!(
        repo_caches(&machine, &[]),
        vec![
            PathBuf::from("/a"),
            PathBuf::from("/b"),
            PathBuf::from("/ws/c"),
            PathBuf::from("/home/u/d"),
        ]
    );
}

#[test]
fn empty_and_negated_repository_caches_are_skipped_and_duplicates_removed() {
    let machine = Machine::local().file(
        "/ws/.bazelrc",
        "build --repository_cache=\nbuild --norepository_cache\nbuild --repository_cache=/a\ntest --repository_cache=/a\nbuild --repository_cache_urls_as_default_canonical_id",
    );
    assert_eq!(repo_caches(&machine, &[]), vec![PathBuf::from("/a")]);
}

#[test]
fn output_user_roots_follow_dx_startup_options_then_rc() {
    let machine = Machine::local().file(
        "/ws/.bazelrc",
        "startup --output_user_root=/rc\nstartup:linux --output_user_root /rc2\nbuild --output_user_root=/ignored",
    );
    let caches = repo_caches(&machine, &["--output_user_root=/dx"]);
    assert_eq!(
        caches[..3],
        [
            PathBuf::from("/dx/cache/repos/v1"),
            PathBuf::from("/rc/cache/repos/v1"),
            PathBuf::from("/rc2/cache/repos/v1"),
        ]
    );
    assert!(!caches.contains(&PathBuf::from("/ignored/cache/repos/v1")));
}

#[test]
fn default_user_roots_follow_test_tmpdir_then_xdg_then_home() {
    let machine = Machine::local().env("USER", "me").env("TEST_TMPDIR", "/tt");
    let caches = repo_caches(&machine, &[]);
    assert_eq!(
        caches[..5],
        [
            user_default("/tt"),
            user_default("/xdg/bazel"),
            user_default("/home/u/.cache/bazel"),
            user_default("/home/u/Library/Caches/bazel"),
            user_default("/private/var/tmp"),
        ]
    );
}

#[test]
fn no_user_name_means_no_default_user_roots() {
    let machine = Machine::local();
    assert_eq!(repo_caches(&machine, &[]), <[PathBuf; 0]>::default());
    let logname = Machine::local().env("LOGNAME", "me");
    assert_eq!(
        repo_caches(&logname, &[]).first(),
        Some(&user_default("/xdg/bazel"))
    );
}

fn ws_policy(text: &str) -> BazelRcPolicy {
    Machine::local().file("/ws/.bazelrc", text).policy()
}

#[test]
fn an_unused_config_group_suppresses_no_resource() {
    let policy = ws_policy("build:big --local_resources=cpu=32\n");
    assert_eq!(policy.local_cpu, VerbMask::ALL);
    let config_policy = ws_policy("build:big --local_resources=cpu=32\nbuild --config=big\n");
    assert_eq!(resources(&config_policy), (false, true));
}

#[test]
fn build_beats_common_for_resources() {
    let policy =
        ws_policy("build --local_resources=cpu=4\ncommon --local_resources=cpu=HOST_CPUS*.75\n");
    assert!(!policy.local_cpu.contains("build"));
    let common_policy =
        ws_policy("common --local_resources=cpu=4\nbuild --local_resources=cpu=HOST_CPUS*.75\n");
    assert!(common_policy.local_cpu.contains("build"));
}

#[test]
fn a_test_only_resource_line_leaves_build_and_run_free() {
    let policy = ws_policy("test --local_resources=memory=2048\n");
    for verb in ["build", "run"] {
        assert!(policy.local_memory.contains(verb), "{verb}");
    }
    for verb in ["test", "coverage"] {
        assert!(!policy.local_memory.contains(verb), "{verb}");
    }
    let share = LocalShare {
        cpus: 2,
        memory_mb: 1024,
    };
    let test = policy.verb_options("test", Some(&share), &[]);
    assert!(!test.iter().any(|flag| flag.contains("memory")));
    let build = policy.verb_options("build", Some(&share), &[]);
    assert!(build.iter().any(|flag| flag.contains("memory")));
}

#[test]
fn the_last_rc_file_wins_for_resources() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "build --local_resources=cpu=4\n")
        .file(
            "/home/u/.bazelrc",
            "build --local_resources=cpu=HOST_CPUS*.75\n",
        )
        .policy();
    assert!(policy.local_cpu.contains("build"));
}

#[test]
fn a_platform_config_resource_suppresses_cpu() {
    let text =
        format!("common --enable_platform_specific_config\nbuild:{OS} --local_resources=cpu=2\n");
    assert!(!ws_policy(&text).local_cpu.contains("build"));
}

#[test]
fn disk_cache_follows_config_expansion() {
    let policy = ws_policy("build --config=cache\nbuild:cache --disk_cache=/x\n");
    assert_eq!(policy.disk_cache, None);
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/x")));
    let text = format!("common --enable_platform_specific_config\nbuild:{OS} --disk_cache=/p\n");
    assert_eq!(ws_policy(&text).bazel_disk_cache, Some(PathBuf::from("/p")));
    let nodisk_policy = ws_policy("build --disk_cache=/x\nbuild --nodisk_cache\n");
    assert_eq!(
        (nodisk_policy.disk_cache, nodisk_policy.bazel_disk_cache),
        (None, None)
    );
    let off_policy =
        ws_policy("common --disk_cache=/c\nbuild --config=off\nbuild:off --nodisk_cache\n");
    assert_eq!(off_policy.bazel_disk_cache, None);
    let cycle_policy =
        ws_policy("build --config=a\nbuild:a --config=b --disk_cache=/a\nbuild:b --config=a\n");
    assert_eq!(cycle_policy.bazel_disk_cache, Some(PathBuf::from("/a")));
}

#[test]
fn a_latin1_comment_keeps_the_user_disk_cache_and_memory() {
    let text = decode(
        b"# M\xFCller's build\nbuild --disk_cache=/x\nbuild --local_resources=memory=4096\n",
    );
    let policy = Machine::local().file("/ws/.bazelrc", &text).policy();
    assert_eq!(policy.disk_cache, None);
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/x")));
    assert_eq!(resources(&policy), (true, false));
}

#[test]
fn a_bom_prefixed_rc_parses_its_first_build_line() {
    let text = decode(b"\xEF\xBB\xBFbuild --disk_cache=/x\n");
    let policy = Machine::local().file("/ws/.bazelrc", &text).policy();
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/x")));
}

#[test]
fn read_file_decodes_bytes_and_drops_a_bom() {
    let dir = dx_test_scratch::scratch("dx-rc-decode-").unwrap();
    let path = dir.path().join(".bazelrc");
    fs::write(&path, b"\xEF\xBB\xBF# M\xFCller\nbuild --disk_cache=/x\n").expect("write");
    assert_eq!(
        read_file(&path).as_deref(),
        Some("# M\u{fffd}ller\nbuild --disk_cache=/x\n")
    );
}

#[test]
fn read_file_is_none_for_a_missing_or_unreadable_path() {
    let dir = dx_test_scratch::scratch("dx-rc-missing-").unwrap();
    assert_eq!(read_file(&dir.path().join("absent.bazelrc")), None);
    assert_eq!(read_file(dir.path()), None);
}

#[cfg(unix)]
#[test]
fn read_file_skips_an_rc_that_links_to_a_device() {
    let dir = dx_test_scratch::scratch("dx-rc-device-").unwrap();
    let path = dir.path().join(".bazelrc");
    std::os::unix::fs::symlink("/dev/zero", &path).expect("symlink");
    assert_eq!(read_file(&path), None);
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

#[cfg(windows)]
#[test]
fn import_path_reads_under_a_verbatim_workspace() {
    let dir = dx_test_scratch::scratch("dx-rc-verbatim-").unwrap();
    let ws = fs::canonicalize(dir.path()).expect("canonicalize");
    assert!(matches!(
        ws.components().next(),
        Some(std::path::Component::Prefix(prefix)) if prefix.kind().is_verbatim()
    ));
    fs::create_dir_all(ws.join("tools")).expect("mkdir");
    fs::write(ws.join("tools").join("x.bazelrc"), "build --x\n").expect("write");
    assert_eq!(
        read_file(&import_path("%workspace%/tools/x.bazelrc", &ws)).as_deref(),
        Some("build --x\n")
    );
}

#[test]
fn verb_mask_ignores_unknown_verbs() {
    let mask = VerbMask::NONE.with("build").with("not-a-verb");
    assert!(mask.contains("build"));
    assert!(!mask.contains("not-a-verb"));
    assert_eq!(VerbMask::NONE.with("not-a-verb"), VerbMask::NONE);
}

#[test]
fn the_system_rc_is_under_program_data_on_windows_and_etc_elsewhere() {
    let env = |name: &str| (name == "ProgramData").then(|| "C:/ProgramData".to_owned());
    assert_eq!(
        system_rc(&env, true),
        Some(PathBuf::from("C:/ProgramData").join("bazel.bazelrc"))
    );
    assert_eq!(system_rc(&|_| None, true), None);
    assert_eq!(
        system_rc(&env, false),
        Some(PathBuf::from("/etc/bazel.bazelrc"))
    );
}

#[test]
fn an_rc_color_choice_counts_only_when_its_section_and_config_are_active() {
    let chosen = |rc: &str, argv: &[&str]| {
        let owned_argv: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
        ws_policy(rc).rc_color.chosen(&owned_argv)
    };
    assert!(chosen("build --color=yes\n", &["bazel", "build", "//..."]));
    assert!(!chosen("", &["bazel", "build", "//..."]));
    let ci = "build:ci --color=yes\n";
    assert!(!chosen(ci, &["bazel", "build", "//..."]));
    assert!(chosen(ci, &["bazel", "build", "--config=ci", "//..."]));
    assert!(chosen(
        ci,
        &["bazel", "--nosystem_rc", "build", "--config", "ci"]
    ));
    assert!(!chosen(
        ci,
        &["bazel", "run", "//:app", "--", "--config=ci"]
    ));
    assert!(chosen(
        "build:ci --color=yes\nbuild --config=ci\n",
        &["bazel", "build"]
    ));
    let nested = "build:inner --color=yes\nbuild:outer --config=inner\n";
    assert!(chosen(nested, &["bazel", "test", "--config=outer"]));
    assert!(!chosen("test --color=yes\n", &["bazel", "build", "//..."]));
}

#[test]
fn a_slot_idle_adds_a_startup_flag_and_an_idle_delay() {
    let policy = BazelRcPolicy::from_env_in(
        &|name| (name == "HOME").then(|| "/home/u".to_owned()),
        Path::new("/ws"),
        &|_| None,
        Some(LANE),
    );
    assert_eq!(policy.slot_idle_secs, Some(300));
    assert_eq!(policy.gc_idle_delay_secs, Some(100));
    let head = startup_argv_with(&policy, &[]);
    assert!(head.contains(&"--max_idle_secs=300".to_owned()));
    assert!(head.ends_with(&LANE.heap_args(slot_pool::available_memory())));
    let plain = BazelRcPolicy::from_env_in(&|_| None, Path::new("/ws"), &|_| None, None);
    assert_eq!(plain.slot_idle_secs, None);
    assert!(
        !startup_argv_with(&plain, &[])
            .iter()
            .any(|arg| arg.starts_with("--max_idle_secs") || arg.contains("-Xmx"))
    );
}

#[test]
fn a_slot_keeps_the_max_idle_secs_the_rc_already_sets() {
    let rc = "startup --max_idle_secs=120\n";
    let policy = BazelRcPolicy::from_env_in(
        &|name| (name == "HOME").then(|| "/home/u".to_owned()),
        Path::new("/ws"),
        &|path| (path == Path::new("/ws/.bazelrc")).then(|| rc.to_owned()),
        Some(slot_pool::Lane::new(900, slot_pool::BYTES_PER_SLOT)),
    );
    assert_eq!(policy.slot_idle_secs, None);
    assert!(
        !startup_argv_with(&policy, &[])
            .iter()
            .any(|arg| arg.starts_with("--max_idle_secs"))
    );
    assert_eq!(policy.gc_idle_delay_secs, Some(40));
}

#[test]
fn read_only_remote_cache_turns_uploads_off() {
    let policy = Machine::local()
        .env("DX_REMOTE_CACHE_READ_ONLY", "1")
        .policy();
    assert!(policy.remote_cache_read_only);
    let options = policy.verb_options("build", None, &[]);
    assert!(options.contains(&"--noremote_upload_local_results".to_owned()));
    let user = ["--remote_upload_local_results".to_owned()];
    assert!(
        !policy
            .verb_options("build", None, &user)
            .contains(&"--noremote_upload_local_results".to_owned())
    );
    assert!(!Machine::local().policy().remote_cache_read_only);
}

#[test]
fn profile_dir_gives_each_build_call_its_own_trace_and_execution_log() {
    let policy = Machine::local().env("DX_PROFILE_DIR", "/traces").policy();
    let traces: Vec<String> = ["build", "test"]
        .iter()
        .flat_map(|verb| policy.verb_options(verb, None, &[]))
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
        let options = policy.verb_options(verb, None, &[]);
        let value = |flag: &str, suffix: &str| {
            options
                .iter()
                .find_map(|option| option.strip_prefix(flag)?.strip_suffix(suffix))
                .map(str::to_owned)
        };
        let trace = value("--profile=", ".json.gz");
        let log = value("--execution_log_compact_file=", ".execlog.zst");
        assert!(trace.is_some(), "{options:?}");
        assert_eq!(log, trace, "{options:?}");
    }
    for log in [
        "--execution_log_compact_file=/mine.zst",
        "--execution_log_json_file=/mine.json",
        "--execution_log_binary_file=/mine.bin",
    ] {
        let user = ["--profile=/mine.json".to_owned(), log.to_owned()];
        let options = policy.verb_options("build", None, &user);
        assert!(!options.iter().any(|option| option.starts_with("--profile")));
        assert!(
            !options
                .iter()
                .any(|option| option.starts_with("--execution_log")),
            "{log}: {options:?}"
        );
    }
    assert_eq!(
        policy.verb_options("query", None, &[]),
        <[String; 0]>::default()
    );
    assert_eq!(Machine::local().policy().profile_dir, None);
}

#[test]
fn ensure_profile_dir_creates_the_directory_or_reports_why_not() {
    let scratch = dx_test_scratch::scratch("dx-rc-profile-").unwrap();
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

#[test]
fn bazelrc_env_file_counts_for_the_gc_bound() {
    let policy = Machine::local()
        .env("BAZELRC", "/x/extra.bazelrc")
        .file(
            "/x/extra.bazelrc",
            "build --experimental_disk_cache_gc_max_size=50G\n",
        )
        .policy();
    assert!(!policy.gc.disk);
}

#[test]
fn mid_line_comment_does_not_set_a_flag() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "build --jobs=4 # --disk_cache=/x\n")
        .policy();
    assert_eq!(policy.disk_cache, Some(local_cache()));
}

#[test]
fn continued_line_flag_is_seen() {
    let policy = Machine::local()
        .file(
            "/ws/.bazelrc",
            "build --jobs=4 \\\n  --experimental_disk_cache_gc_max_age=3d\n",
        )
        .policy();
    assert!(!policy.gc.disk);
}

fn downloader(machine: &Machine, read_user_rc: bool, options: &[&str]) -> Option<PathBuf> {
    downloader_config(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        read_user_rc,
        &[],
        &strings(options),
    )
}

#[test]
fn the_last_effective_downloader_config_for_run_wins() {
    let machine = Machine::local()
        .file(
            "/ws/.bazelrc",
            "common --downloader_config=tools/a.cfg\nbuild --downloader_config %workspace%/b.cfg\ntest --downloader_config=/ignored.cfg\n",
        )
        .file("/home/u/.bazelrc", "run --downloader_config=/abs/c.cfg\n");
    let workspace_b = PathBuf::from("/ws").join("b.cfg");
    assert_eq!(downloader(&machine, false, &[]), Some(workspace_b));
    assert_eq!(
        downloader(&machine, true, &[]),
        Some(PathBuf::from("/abs/c.cfg"))
    );
    let mut flagged = PathBuf::from("/ws");
    flagged.extend(["tools", "d.cfg"]);
    assert_eq!(
        downloader(&machine, true, &["--downloader_config=tools/d.cfg"]),
        Some(flagged)
    );
    assert_eq!(downloader(&machine, true, &["--downloader_config="]), None);
}

#[test]
fn no_downloader_config_is_none() {
    let machine = Machine::local().file("/ws/.bazelrc", "build --jobs=4\n");
    assert_eq!(downloader(&machine, true, &[]), None);
}

fn slot_policy(rc: &str, env: &[(&str, &str)]) -> BazelRcPolicy {
    BazelRcPolicy::from_env_with(
        &|name| {
            env.iter()
                .find(|entry| entry.0 == name)
                .map(|entry| (*entry.1).to_owned())
                .or_else(|| (name == "HOME").then(|| "/home/u".to_owned()))
        },
        Path::new("/ws"),
        &|path| (path == Path::new("/ws/.bazelrc")).then(|| rc.to_owned()),
        Some(LANE),
        SLOT_MEMORY,
    )
}

fn without_xmx() -> Vec<String> {
    slot_pool::HEAP_RETURN_ARGS.map(str::to_owned).to_vec()
}

#[test]
fn a_user_heap_in_a_startup_rc_line_wins() {
    for rc in [
        "startup --host_jvm_args=-Xmx4g\n",
        "startup --host_jvm_args -Xmx4g\n",
        "startup --max_idle_secs=9 --host_jvm_args=-Xmx512m\n",
    ] {
        let policy = slot_policy(rc, &[]);
        assert_eq!(policy.slot_heap_args, without_xmx(), "{rc}");
        assert!(
            !startup_argv_with(&policy, &[])
                .iter()
                .any(|arg| arg.contains("-Xmx"))
        );
    }
}

#[test]
fn a_user_jvm_flag_drops_only_the_same_dx_flag_group() {
    let ours = LANE.heap_args(SLOT_MEMORY);
    for (rc, dropped) in [
        (
            "startup --host_jvm_args=-XX:MinHeapFreeRatio=20\n",
            &["-XX:MinHeapFreeRatio=", "-XX:MaxHeapFreeRatio="][..],
        ),
        (
            "startup --host_jvm_args=-XX:MaxHeapFreeRatio=90\n",
            &["-XX:MinHeapFreeRatio=", "-XX:MaxHeapFreeRatio="][..],
        ),
        (
            "startup --host_jvm_args=-XX:G1PeriodicGCInterval=0\n",
            &["-XX:G1PeriodicGCInterval="][..],
        ),
    ] {
        let expected: Vec<String> = ours
            .iter()
            .filter(|arg| !dropped.iter().any(|flag| arg.contains(flag)))
            .cloned()
            .collect();
        assert_eq!(slot_policy(rc, &[]).slot_heap_args, expected, "{rc}");
        assert_eq!(expected.len(), ours.len() - dropped.len(), "{rc}");
    }
}

#[test]
fn a_user_heap_in_the_jvm_environment_wins() {
    let ours = LANE.heap_args(SLOT_MEMORY);
    for name in ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS"] {
        let policy = slot_policy("", &[(name, "-Dx=1 -Xmx2g")]);
        assert_eq!(policy.slot_heap_args, without_xmx(), "{name}");
        let ratio = slot_policy("", &[(name, "-XX:MaxHeapFreeRatio=30")]);
        let kept: Vec<String> = ours
            .iter()
            .filter(|arg| !arg.contains("HeapFreeRatio"))
            .cloned()
            .collect();
        assert_eq!(ratio.slot_heap_args, kept, "{name}");
    }
}

#[test]
fn other_jvm_args_and_build_lines_leave_the_slot_heap_ours() {
    for rc in [
        "",
        "startup --host_jvm_args=-XX:MaxHeapFreeRatio=30\n",
        "build --host_jvm_args=-Xmx4g\n",
        "startup --host_jvm_args=-Dnote=-Xmx4g\n",
    ] {
        let args = slot_policy(rc, &[]).slot_heap_args;
        assert!(args.first().is_some_and(|arg| arg.contains("-Xmx")), "{rc}");
    }
    assert_eq!(
        slot_policy("", &[("JAVA_TOOL_OPTIONS", "-Xms1g")]).slot_heap_args,
        LANE.heap_args(SLOT_MEMORY)
    );
}

fn preset_policy(preset: &str, user: &str) -> BazelRcPolicy {
    let workspace = "try-import %workspace%/.dx/bazelrc\ntry-import %workspace%/user.bazelrc\n";
    BazelRcPolicy::from_env_with(
        &|name| (name == "HOME").then(|| "/home/u".to_owned()),
        Path::new("/ws"),
        &|path| {
            [
                ("/ws/.bazelrc", workspace),
                ("/ws/.dx/bazelrc", preset),
                ("/ws/user.bazelrc", user),
            ]
            .into_iter()
            .find(|entry| path == Path::new(entry.0))
            .map(|entry| entry.1.to_owned())
        },
        Some(LANE),
        SLOT_MEMORY,
    )
}

#[test]
fn preset_heap_flags_leave_the_slot_heap_ours() {
    let rc = "startup --host_jvm_args=-XX:MaxHeapFreeRatio=30\n\
              startup --host_jvm_args=-XX:MinHeapFreeRatio=10\n\
              startup --host_jvm_args=-XX:G1PeriodicGCInterval=0\n\
              startup --host_jvm_args=-Xmx4g\n";
    let ours = LANE.heap_args(SLOT_MEMORY);
    let preset = preset_policy(rc, "");
    assert_eq!(preset.slot_heap_args, ours);
    assert!(startup_argv_with(&preset, &[]).ends_with(&ours));
    assert_eq!(preset_policy("", rc).slot_heap_args, Vec::<String>::new());
}

#[test]
fn a_preset_max_idle_secs_leaves_the_slot_idle_ours() {
    let rc = "startup --max_idle_secs=10800\n";
    let preset = preset_policy(rc, "");
    assert_eq!(preset.slot_idle_secs, Some(300));
    assert_eq!(preset.gc_idle_delay_secs, Some(100));
    assert!(startup_argv_with(&preset, &[]).contains(&"--max_idle_secs=300".to_owned()));
    let user = preset_policy(rc, "startup --max_idle_secs=120\n");
    assert_eq!(user.slot_idle_secs, None);
    assert_eq!(user.gc_idle_delay_secs, Some(40));
}

#[test]
fn no_slot_idle_means_no_heap_flag() {
    let policy = BazelRcPolicy::from_env_in(&|_| None, Path::new("/ws"), &|_| None, None);
    assert_eq!(policy.slot_heap_args, Vec::<String>::new());
    assert_eq!(policy.slot_worker_mb, None);
}

fn worker_limit(policy: &BazelRcPolicy, verb: &str, user: &[&str]) -> Option<String> {
    let tokens: Vec<String> = user.iter().map(|arg| (*arg).to_owned()).collect();
    policy
        .verb_options(verb, None, &tokens)
        .into_iter()
        .find(|option| option.starts_with(WORKER_LIMIT_FLAG))
}

#[test]
fn a_slot_sets_its_worker_limit_unless_the_user_does() {
    let ours = Some(format!("{WORKER_LIMIT_FLAG}=1638"));
    assert_eq!(SLOT_MEMORY.map(|total| LANE.worker_mb(total)), Some(1638));
    for (rc, verb, user, expected) in [
        ("", "build", &[][..], &ours),
        (
            "build --experimental_total_worker_memory_limit_mb=4096\n",
            "build",
            &[],
            &ours,
        ),
        (
            "build --experimental_total_worker_memory_limit_mb=1536\n",
            "build",
            &[],
            &None,
        ),
        (
            "common --experimental_total_worker_memory_limit_mb 1536\n",
            "run",
            &[],
            &None,
        ),
        (
            "build --experimental_total_worker_memory_limit_mb=1536\n",
            "test",
            &[],
            &None,
        ),
        (
            "test --experimental_total_worker_memory_limit_mb=1536\n",
            "test",
            &[],
            &None,
        ),
        (
            "test --experimental_total_worker_memory_limit_mb=1536\n",
            "build",
            &[],
            &ours,
        ),
        (
            "coverage --experimental_total_worker_memory_limit_mb=1536\n",
            "coverage",
            &[],
            &None,
        ),
        (
            "build:mem --experimental_total_worker_memory_limit_mb=1536\n",
            "build",
            &[],
            &ours,
        ),
        (
            "build:mem --experimental_total_worker_memory_limit_mb=1536\n",
            "build",
            &["--config=mem"],
            &None,
        ),
        (
            "",
            "build",
            &["--experimental_total_worker_memory_limit_mb=512"],
            &None,
        ),
    ] {
        assert_eq!(
            &worker_limit(&slot_policy(rc, &[]), verb, user),
            expected,
            "{rc} {verb} {user:?}"
        );
    }
}

#[test]
fn the_user_worker_limit_is_the_largest_one_any_build_verb_gets() {
    let limit = |rc: &str, user: &[&str]| {
        let options: Vec<String> = user.iter().map(|arg| (*arg).to_owned()).collect();
        user_worker_limit_mb(
            &|name| (name == "HOME").then(|| "/home/u".to_owned()),
            Path::new("/ws"),
            &|path| (path == Path::new("/ws/.bazelrc")).then(|| rc.to_owned()),
            &options,
        )
    };
    assert_eq!(limit("", &[]), None);
    assert_eq!(
        limit(
            "build --experimental_total_worker_memory_limit_mb=4096\n",
            &[]
        ),
        None
    );
    let both = "build --experimental_total_worker_memory_limit_mb=1024\n\
                test --experimental_total_worker_memory_limit_mb=3000\n";
    assert_eq!(limit(both, &[]), Some(3000));
    let config = "build:mem --experimental_total_worker_memory_limit_mb=2048\n";
    assert_eq!(limit(config, &[]), None);
    assert_eq!(limit(config, &["--config=mem"]), Some(2048));
}

fn shm_choice(machine: &Machine, linux: bool, ci: bool, free: Option<u64>) -> Option<String> {
    let lines = sections::load_rc(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        true,
        &[],
    );
    choose_sandbox_base(&lines, linux, ci, free)
}

#[test]
fn dev_shm_hosts_the_sandbox_only_on_roomy_linux_outside_ci() {
    let machine = Machine::local();
    let shm = Some("/dev/shm".to_owned());
    assert_eq!(shm_choice(&machine, true, false, Some(8 * GIB)), shm);
    assert_eq!(shm_choice(&machine, true, false, Some(8 * GIB - 1)), None);
    assert_eq!(shm_choice(&machine, true, false, Some(64 << 20u32)), None);
    assert_eq!(shm_choice(&machine, true, false, None), None);
    assert_eq!(shm_choice(&machine, true, true, Some(64 * GIB)), None);
    assert_eq!(shm_choice(&machine, false, false, Some(64 * GIB)), None);
}

#[test]
fn an_rc_sandbox_base_keeps_dx_from_adding_its_own() {
    for text in [
        "build --sandbox_base=/mnt/fast\n",
        "build --experimental_sandbox_base=/mnt/fast\n",
        "build --sandbox_base /mnt/fast\n",
        "build:fast --sandbox_base=/mnt/fast\n",
        "common:ci --experimental_sandbox_base=/mnt/fast\n",
    ] {
        for path in ["/ws/.bazelrc", "/home/u/.bazelrc", SYSTEM_RC] {
            let machine = Machine::local().file(path, text);
            assert_eq!(
                shm_choice(&machine, true, false, Some(64 * GIB)),
                None,
                "{path}: {text}"
            );
        }
    }
    let unrelated = Machine::local().file("/ws/.bazelrc", "build --sandbox_debug\n");
    assert!(shm_choice(&unrelated, true, false, Some(64 * GIB)).is_some());
}

#[test]
fn a_command_line_sandbox_base_keeps_dx_from_adding_its_own() {
    let mut policy = Machine::local().policy();
    policy.sandbox_base = Some("/dev/shm".to_owned());
    assert_eq!(
        policy
            .verb_options("test", None, &[])
            .last()
            .map(String::as_str),
        Some("--sandbox_base=/dev/shm")
    );
    for user in [
        &["--sandbox_base=/x"][..],
        &["--sandbox_base", "/x"],
        &["--experimental_sandbox_base=/x"],
        &["--experimental_sandbox_base", "/x"],
    ] {
        let tokens: Vec<String> = user.iter().map(|arg| (*arg).to_owned()).collect();
        assert!(
            !policy
                .verb_options("test", None, &tokens)
                .iter()
                .any(|option| option.starts_with("--sandbox_base")),
            "{tokens:?}"
        );
    }
    assert_eq!(
        policy.verb_options("query", None, &[]),
        Vec::<String>::new()
    );
}

#[test]
fn dev_shm_hosts_the_sandbox_only_when_the_lane_share_has_room() {
    let mut policy = Machine::local().policy();
    policy.sandbox_base = Some("/dev/shm".to_owned());
    let options =
        |memory_mb: u64| policy.verb_options("test", Some(&LocalShare::new(4, memory_mb)), &[]);
    let roomy = options(3u64 << 10u32);
    assert!(roomy.contains(&"--sandbox_base=/dev/shm".to_owned()));
    assert!(roomy.contains(&"--local_resources=memory=1024".to_owned()));
    let tight = options((3u64 << 10u32) - 1);
    assert!(
        !tight
            .iter()
            .any(|option| option.starts_with("--sandbox_base"))
    );
    assert!(tight.contains(&"--local_resources=memory=3071".to_owned()));
}

const NESTED_RC: &str = "common --enable_platform_specific_config\nbuild:linux --test_env=DX_NESTED_SHARED=/var/tmp/dx-nested\nbuild:macos --test_env=DX_NESTED_SHARED=/var/tmp/dx-nested\nbuild:windows --test_env=DX_NESTED_SHARED=D:/dx-nested\n";

fn nested_options(policy: &BazelRcPolicy, verb: &str, user: &[String]) -> Vec<String> {
    policy
        .verb_options(verb, None, user)
        .into_iter()
        .filter(|option| option.starts_with("--sandbox_writable_path"))
        .collect()
}

#[cfg(unix)]
#[test]
fn the_test_and_coverage_verbs_get_the_nested_shared_dir_as_a_writable_path() {
    let policy = Machine::local().file("/ws/.bazelrc", NESTED_RC).policy();
    assert_eq!(
        policy.nested_shared,
        Some(PathBuf::from("/var/tmp/dx-nested"))
    );
    for verb in ["test", "coverage"] {
        assert_eq!(
            nested_options(&policy, verb, &[]),
            ["--sandbox_writable_path=/var/tmp/dx-nested"],
            "{verb}"
        );
    }
    for verb in ["build", "run", "query", "info"] {
        assert!(nested_options(&policy, verb, &[]).is_empty(), "{verb}");
    }
}

#[cfg(unix)]
#[test]
fn a_user_or_rc_writable_path_wins_over_the_nested_shared_dir() {
    for (path, text) in [
        ("/ws/.bazelrc", "test --sandbox_writable_path=/x\n"),
        ("/home/u/.bazelrc", "test --sandbox_writable_path=/x\n"),
    ] {
        let policy = Machine::local()
            .file("/ws/.bazelrc", NESTED_RC)
            .file(path, text)
            .policy();
        assert_eq!(policy.nested_shared, None, "{path}");
    }
    let policy = Machine::local().file("/ws/.bazelrc", NESTED_RC).policy();
    for user in [
        vec!["--sandbox_writable_path=/y".to_owned()],
        vec!["--sandbox_writable_path".to_owned(), "/y".to_owned()],
    ] {
        assert!(
            nested_options(&policy, "test", &user).is_empty(),
            "{user:?}"
        );
    }
}

#[test]
fn without_a_nested_shared_test_env_no_writable_path_is_added() {
    let policy = Machine::local().policy();
    assert_eq!(policy.nested_shared, None);
    assert_eq!(nested_options(&policy, "test", &[]), Vec::<String>::new());
}

#[cfg(windows)]
#[test]
fn windows_gets_no_nested_writable_path() {
    let policy = Machine::local().file("/ws/.bazelrc", NESTED_RC).policy();
    assert_eq!(policy.nested_shared, None);
}

#[test]
fn ensure_nested_shared_dir_creates_it_or_drops_the_flag_with_a_warning() {
    let scratch = dx_test_scratch::scratch("dx-rc-nested-").unwrap();
    let made = scratch.path().join("a").join("nested");
    let mut policy = BazelRcPolicy {
        nested_shared: Some(made.clone()),
        ..BazelRcPolicy::hermetic()
    };
    policy.ensure_nested_shared_dir();
    assert_eq!(policy.nested_shared, Some(made.clone()));
    assert!(made.is_dir());
    let file = scratch.path().join("file");
    fs::write(&file, "").unwrap();
    let mut blocked = BazelRcPolicy {
        nested_shared: Some(file.join("sub")),
        ..BazelRcPolicy::hermetic()
    };
    blocked.ensure_nested_shared_dir();
    assert_eq!(blocked.nested_shared, None);
}

const BUILDBUDDY: &str = "grpcs://remote.buildbuddy.io";

fn buildbuddy_key_file() -> PathBuf {
    Path::new("/home/u/.config")
        .join("dx")
        .join("remote-cache")
        .join("remote.buildbuddy.io")
}

impl Machine {
    fn key_file(self) -> Self {
        let path = buildbuddy_key_file();
        let mut machine = self;
        drop(machine.files.insert(path, "k3y\n".to_owned()));
        machine
    }

    fn remote_policy(&self, workspace: &str, upload: bool) -> BazelRcPolicy {
        let env_get = |name: &str| self.env.get(name).cloned();
        let read = |path: &Path| self.files.get(path).cloned();
        let mut policy = BazelRcPolicy::from_env(&env_get, Path::new(workspace), &read);
        let cache = RemoteCache::new(
            BUILDBUDDY.to_owned(),
            Some("x-buildbuddy-api-key".to_owned()),
            upload,
        );
        policy.use_remote_cache(Some(cache), &env_get, &read);
        if let Some(state) = policy.remote.as_mut() {
            state.helper = Some(PathBuf::from("/xdg/helper.sh"));
        }
        policy
    }
}

fn remote_flags(policy: &BazelRcPolicy, verb: &str, user: &[&str]) -> Vec<String> {
    let user: Vec<String> = user.iter().map(|flag| (*flag).to_owned()).collect();
    policy
        .verb_options(verb, None, &user)
        .into_iter()
        .filter(|option| {
            option.starts_with("--remote")
                || option.starts_with("--credential_helper")
                || option.starts_with("--noremote")
                || option.starts_with("--incompatible_remote")
                || option.starts_with("--experimental_fetch_all_coverage")
        })
        .collect()
}

#[test]
fn a_machine_key_file_turns_the_cache_on_in_every_checkout_and_slot() {
    let machine = Machine::local().key_file();
    let want = vec![
        format!("--remote_cache={BUILDBUDDY}"),
        "--remote_cache_compression".to_owned(),
        "--remote_local_fallback".to_owned(),
        "--incompatible_remote_local_fallback_for_remote_cache".to_owned(),
        "--remote_download_toplevel".to_owned(),
        "--credential_helper=remote.buildbuddy.io=/xdg/helper.sh".to_owned(),
    ];
    for workspace in ["/ws", "/home/u/.cache/dx/worktrees/ws/7"] {
        let policy = machine.remote_policy(workspace, true);
        assert_eq!(remote_flags(&policy, "build", &[]), want, "{workspace}");
        assert_eq!(policy.remote_cache_gap("build", &[]), None, "{workspace}");
        assert!(
            matches!(
                policy.remote.as_ref().map(|state| &state.status),
                Some(remote_cache::RemoteStatus::Active(remote_cache::Credential::File(path)))
                    if *path == buildbuddy_key_file()
            ),
            "{workspace}"
        );
    }
    assert_eq!(
        remote_flags(&machine.remote_policy("/ws", true), "query", &[]),
        Vec::<String>::new()
    );
}

#[test]
fn the_key_variable_turns_the_cache_on_without_a_key_file() {
    let policy = Machine::local()
        .env("DX_REMOTE_CACHE_KEY", "k3y")
        .remote_policy("/ws", true);
    assert!(remote_flags(&policy, "test", &[]).contains(&format!("--remote_cache={BUILDBUDDY}")));
    assert!(matches!(
        policy.remote.as_ref().map(|state| &state.status),
        Some(remote_cache::RemoteStatus::Active(
            remote_cache::Credential::Env("DX_REMOTE_CACHE_KEY")
        ))
    ));
}

#[test]
fn an_existing_buildbuddy_key_turns_the_cache_on() {
    let from_file = Machine::local()
        .file("/home/u/.config/buildbuddy/key", "k3y")
        .remote_policy("/ws", true);
    assert!(
        remote_flags(&from_file, "build", &[]).contains(&format!("--remote_cache={BUILDBUDDY}"))
    );
    let from_env = Machine::local()
        .env("BUILDBUDDY_API_KEY", "k3y")
        .remote_policy("/ws", true);
    assert!(
        remote_flags(&from_env, "build", &[]).contains(&format!("--remote_cache={BUILDBUDDY}"))
    );
}

#[test]
fn without_a_key_the_cache_stays_off_and_the_gap_names_the_fix() {
    let policy = Machine::local().remote_policy("/ws", true);
    assert_eq!(remote_flags(&policy, "build", &[]), Vec::<String>::new());
    let gap = policy.remote_cache_gap("build", &[]).expect("gap");
    assert!(gap.contains(BUILDBUDDY), "{gap}");
    assert!(gap.contains("DX_REMOTE_CACHE_KEY"), "{gap}");
    assert!(
        gap.contains(&buildbuddy_key_file().display().to_string()),
        "{gap}"
    );
    let off = Machine::local()
        .env("DX_REMOTE_CACHE", "off")
        .remote_policy("/ws", true);
    assert_eq!(remote_flags(&off, "build", &[]), Vec::<String>::new());
    assert_eq!(off.remote_cache_gap("build", &[]), None);
}

#[test]
fn a_remote_cache_from_the_rc_files_or_command_line_wins() {
    let rc = Machine::local()
        .file(
            "/ws/.bazelrc",
            "common:bb --remote_cache=grpcs://other.example\n",
        )
        .remote_policy("/ws", true);
    assert_eq!(remote_flags(&rc, "build", &[]), Vec::<String>::new());
    assert!(rc.remote_cache_gap("build", &[]).is_some());
    assert_eq!(
        remote_flags(&rc, "build", &["--config=bb"]),
        Vec::<String>::new()
    );
    assert_eq!(
        rc.remote_cache_gap("build", &["--config=bb".to_owned()]),
        None
    );
    let keyed = Machine::local()
        .key_file()
        .file(
            "/ws/.bazelrc",
            "common:bb --remote_cache=grpcs://other.example\n",
        )
        .remote_policy("/ws", true);
    assert_eq!(
        remote_flags(&keyed, "build", &["--config=bb"]),
        Vec::<String>::new()
    );
    assert_eq!(
        remote_flags(&keyed, "build", &["--remote_cache="]),
        Vec::<String>::new()
    );
}

#[test]
fn an_rc_naming_the_same_cache_still_gets_the_dx_credentials() {
    let rc = format!("common:bb-ro --remote_cache={BUILDBUDDY}/\ncommon --config=bb-ro\n");
    let keyed = Machine::local()
        .key_file()
        .file("/ws/user.bazelrc", &rc)
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .remote_policy("/ws", true);
    assert!(
        remote_flags(&keyed, "build", &[])
            .contains(&"--credential_helper=remote.buildbuddy.io=/xdg/helper.sh".to_owned())
    );
    let keyless = Machine::local()
        .file("/ws/user.bazelrc", &rc)
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .remote_policy("/ws", true);
    assert!(keyless.remote_cache_gap("build", &[]).is_some());
}

#[test]
fn coverage_read_only_and_user_download_modes_shape_the_flags() {
    let policy = Machine::local().key_file().remote_policy("/ws", false);
    let coverage = remote_flags(&policy, "coverage", &[]);
    assert!(coverage.contains(&"--experimental_fetch_all_coverage_outputs".to_owned()));
    assert!(coverage.contains(&"--noremote_upload_local_results".to_owned()));
    let minimal = remote_flags(&policy, "build", &["--remote_download_minimal"]);
    assert!(!minimal.contains(&"--remote_download_toplevel".to_owned()));
    let uploads = remote_flags(&policy, "build", &["--remote_upload_local_results"]);
    assert!(!uploads.contains(&"--noremote_upload_local_results".to_owned()));
}

#[test]
fn an_rc_or_argument_compression_setting_wins_over_the_injected_one() {
    let compression = "--remote_cache_compression".to_owned();
    let policy = Machine::local().key_file().remote_policy("/ws", true);
    assert!(remote_flags(&policy, "build", &[]).contains(&compression));
    let argument = remote_flags(&policy, "build", &["--noremote_cache_compression"]);
    assert!(!argument.contains(&compression), "{argument:?}");
    let rc = Machine::local()
        .key_file()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file("/ws/user.bazelrc", "common --noremote_cache_compression\n")
        .remote_policy("/ws", true);
    let from_rc = remote_flags(&rc, "build", &[]);
    assert!(!from_rc.contains(&compression), "{from_rc:?}");
}

#[test]
fn nested_bazel_tests_never_use_the_remote_cache() {
    let policy = Machine::local()
        .key_file()
        .env("BAZEL_TEST", "1")
        .remote_policy("/ws", true);
    assert_eq!(policy.remote, None);
}

fn slot_machine(user: &str) -> Machine {
    Machine::local()
        .key_file()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file("/ws/user.bazelrc", user)
}

impl Machine {
    fn slot_policy(&self, remote: bool) -> BazelRcPolicy {
        let env_get = |name: &str| self.env.get(name).cloned();
        let read = |path: &Path| self.files.get(path).cloned();
        let mut policy = BazelRcPolicy::from_env_in(&env_get, Path::new("/ws"), &read, Some(LANE));
        let cache = RemoteCache::new(
            BUILDBUDDY.to_owned(),
            Some("x-buildbuddy-api-key".to_owned()),
            true,
        );
        policy.use_remote_cache(remote.then_some(cache), &env_get, &read);
        if let Some(state) = policy.remote.as_mut() {
            state.helper = Some(PathBuf::from("/xdg/helper.sh"));
        }
        policy.sandbox_base = None;
        policy
    }
}

fn sorted(mut options: Vec<String>) -> Vec<String> {
    options.sort();
    options
}

#[test]
fn the_slot_rc_holds_exactly_the_flags_a_slot_injects_apart_from_the_remote_cache() {
    for user in [
        "",
        "startup --max_idle_secs=120\nbuild --disk_cache=/mine\n",
        "startup --host_jvm_args=-Xmx3g\nbuild --experimental_total_worker_memory_limit_mb=512\n",
    ] {
        let injected = slot_machine(user).slot_policy(false);
        let rc = injected.slot_rc();
        assert!(!rc.is_empty(), "{user:?}");
        let remote = slot_machine(user).slot_policy(true);
        assert_eq!(remote.slot_rc(), rc, "{user:?}");
        let block = slot_machine(&format!("{}\n", rc.join("\n"))).slot_policy(false);
        let startup: Vec<String> = block
            .rc_lines
            .iter()
            .filter(|line| line.is_startup_any())
            .flat_map(|line| line.tokens().to_vec())
            .collect();
        assert_eq!(
            sorted(startup),
            sorted(startup_argv_with(&injected, &[]).split_off(1)),
            "{user:?}"
        );
        let settled = slot_machine(&format!("{}\n{user}", rc.join("\n")));
        assert_eq!(
            startup_argv_with(&settled.slot_policy(true), &[]),
            ["bazel"],
            "{user:?}"
        );
        for verb in RESOURCE_VERBS {
            assert_eq!(
                sorted(sections::effective_options(&block.rc_lines, verb, &[])),
                sorted(injected.verb_options(verb, None, &[])),
                "{user:?} {verb}"
            );
            assert_eq!(
                settled.slot_policy(false).verb_options(verb, None, &[]),
                Vec::<String>::new(),
                "{user:?} {verb}"
            );
            assert_eq!(
                settled.slot_policy(true).verb_options(verb, None, &[]),
                remote_flags(&remote, verb, &[]),
                "{user:?} {verb}"
            );
        }
    }
}

/// (rc path, rc text) pairs a test-only option case writes.
type RcFiles<'a> = &'a [(&'a str, &'a str)];
/// The (rc file, line, option) a test-only option warning names, if any.
type ExpectedWarning<'a> = Option<(&'a Path, usize, &'a str)>;

#[test]
fn a_test_only_configuration_option_warns_once_with_its_line() {
    let ws_rc = Path::new("/ws").join(".bazelrc");
    let home_rc = Path::new("/home/u").join(".bazelrc");
    let cases: [(RcFiles<'_>, ExpectedWarning<'_>); 14] = [
        (
            &[(
                "/ws/.bazelrc",
                "build --jobs=4\ntest --test_env=TOKEN=s3cret\n",
            )],
            Some((&ws_rc, 2, "--test_env")),
        ),
        (
            &[("/ws/.bazelrc", "test --test_arg s3cret --test_env=A\n")],
            Some((&ws_rc, 1, "--test_arg")),
        ),
        (
            &[("/home/u/.bazelrc", "# runs\n\ntest --runs_per_test=3\n")],
            Some((&home_rc, 3, "--runs_per_test")),
        ),
        (
            &[(
                "/ws/.bazelrc",
                "build --jobs=4 \\\n  --keep_going\ntest \\\n  --test_filter=Foo\n",
            )],
            Some((&ws_rc, 3, "--test_filter")),
        ),
        (
            &[("/ws/.bazelrc", "test --notest_runner_fail_fast\n")],
            Some((&ws_rc, 1, "--notest_runner_fail_fast")),
        ),
        (
            &[("/ws/.bazelrc", "common --test_env=A\ntest --test_env=A\n")],
            Some((&ws_rc, 2, "--test_env")),
        ),
        (&[("/ws/.bazelrc", "common --test_env=A\n")], None),
        (
            &[(
                "/ws/.bazelrc",
                "common --test_timeout=60\ntest --test_timeout=60\n",
            )],
            None,
        ),
        (
            &[(
                "/ws/.bazelrc",
                "build --nocache_test_results\ntest --cache_test_results=false\n",
            )],
            None,
        ),
        (
            &[(
                "/ws/.bazelrc",
                "test --test_output=errors --test_tag_filters=-slow --keep_going\n",
            )],
            None,
        ),
        (&[("/ws/.bazelrc", "test:ci --test_env=A\n")], None),
        (&[("/ws/.bazelrc", "test --test_environment=A\n")], None),
        (
            &[
                ("/ws/.bazelrc", "try-import %workspace%/.dx/bazelrc\n"),
                ("/ws/.dx/bazelrc", "test --test_env=A\n"),
            ],
            None,
        ),
        (&[], None),
    ];
    for (files, expected) in cases {
        let policy = files
            .iter()
            .fold(Machine::local(), |machine, (path, text)| {
                machine.file(path, text)
            })
            .policy();
        let warning = policy.test_only_option_warning();
        let wanted = expected.map(|(path, line, option)| {
            format!(
                "dx: warning: {}:{line}: `test {option}` makes build and test re-analyse each other; use `common {option}` or set it on the test target",
                path.display()
            )
        });
        assert_eq!(warning, wanted, "{files:?}");
    }
}
