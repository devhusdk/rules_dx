use super::{LANE, Machine, cache_and_gc};
use crate::rc::{BazelRcPolicy, RESOURCE_VERBS};
use crate::remote_cache::RemoteCache;
use crate::{remote_cache, startup_argv_with};
use std::path::{Path, PathBuf};

#[test]
fn read_only_remote_cache_turns_uploads_off() {
    let policy = Machine::local()
        .env("DX_REMOTE_CACHE_READ_ONLY", "1")
        .policy();
    assert!(policy.remote_cache_read_only);
    assert_eq!(
        [
            remote_flags(&policy, "build", &[]),
            remote_flags(&policy, "build", &["--remote_upload_local_results"]),
        ],
        [
            vec!["--noremote_upload_local_results".to_owned()],
            Vec::new()
        ]
    );
    assert!(!Machine::local().policy().remote_cache_read_only);
}

fn slot_policy(machine: &Machine) -> BazelRcPolicy {
    BazelRcPolicy::from_env_in(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        Some(LANE),
    )
}

#[test]
fn slots_default_to_a_read_only_remote_cache() {
    let slot = slot_policy(&Machine::local());
    assert!(slot.remote_cache_read_only);
    assert_eq!(
        remote_flags(&slot, "build", &[]),
        ["--noremote_upload_local_results"]
    );
    assert!(!Machine::local().policy().remote_cache_read_only);
}

#[test]
fn slot_uploads_come_back_with_the_opt_out() {
    for value in ["0", "false", "no"] {
        let machine = Machine::local().env("DX_REMOTE_CACHE_READ_ONLY", value);
        assert!(!slot_policy(&machine).remote_cache_read_only, "{value}");
    }
    let empty = Machine::local().env("DX_REMOTE_CACHE_READ_ONLY", "");
    assert!(slot_policy(&empty).remote_cache_read_only);
}

#[test]
fn slots_on_ci_keep_uploading() {
    let machine = Machine::local().env("CI", "true");
    assert!(!slot_policy(&machine).remote_cache_read_only);
}

const BUILDBUDDY: &str = "grpcs://remote.buildbuddy.io";

fn buildbuddy_key_file() -> PathBuf {
    Path::new("/home/u")
        .join(".config")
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
        .verb_options(verb, &user)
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

fn buildbuddy_flags(without: &str, read_only: bool) -> Vec<String> {
    let mut flags = vec![
        format!("--remote_cache={BUILDBUDDY}"),
        "--remote_cache_compression".to_owned(),
        "--remote_local_fallback".to_owned(),
        "--incompatible_remote_local_fallback_for_remote_cache".to_owned(),
        "--remote_download_toplevel".to_owned(),
    ];
    if read_only {
        flags.push("--noremote_upload_local_results".to_owned());
    }
    flags.push("--credential_helper=remote.buildbuddy.io=/xdg/helper.sh".to_owned());
    flags.retain(|flag| flag != without);
    flags
}

#[test]
fn a_machine_key_file_turns_the_cache_on_in_every_checkout_and_slot() {
    let machine = Machine::local().key_file();
    let want = buildbuddy_flags("", false);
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
    assert_eq!(
        remote_flags(&policy, "test", &[]),
        buildbuddy_flags("", false)
    );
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
    assert_eq!(
        remote_flags(&from_file, "build", &[]),
        buildbuddy_flags("", false)
    );
    let from_env = Machine::local()
        .env("BUILDBUDDY_API_KEY", "k3y")
        .remote_policy("/ws", true);
    assert_eq!(
        remote_flags(&from_env, "build", &[]),
        buildbuddy_flags("", false)
    );
}

#[test]
fn without_a_key_the_cache_stays_off_and_the_gap_names_the_fix() {
    let policy = Machine::local().remote_policy("/ws", true);
    assert_eq!(remote_flags(&policy, "build", &[]), Vec::<String>::new());
    let gap = policy.remote_cache_gap("build", &[]).expect("gap");
    assert_eq!(
        gap,
        format!(
            "remote cache {BUILDBUDDY} is off: no key found; set DX_REMOTE_CACHE_KEY or write the key to {}",
            buildbuddy_key_file().display()
        )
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
    drop(
        rc.remote_cache_gap("build", &[])
            .expect("other remote cache leaves a gap"),
    );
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
    assert_eq!(
        remote_flags(&keyed, "build", &[]),
        buildbuddy_flags("", false)
    );
    let keyless = Machine::local()
        .file("/ws/user.bazelrc", &rc)
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .remote_policy("/ws", true);
    drop(
        keyless
            .remote_cache_gap("build", &[])
            .expect("keyless rc leaves a gap"),
    );
}

#[test]
fn coverage_read_only_and_user_download_modes_shape_the_flags() {
    let policy = Machine::local().key_file().remote_policy("/ws", false);
    let coverage = remote_flags(&policy, "coverage", &[]);
    assert_eq!(coverage, remote_flags(&policy, "test", &[]));
    assert_eq!(
        [
            coverage,
            remote_flags(&policy, "build", &["--remote_download_minimal"]),
            remote_flags(&policy, "build", &["--remote_upload_local_results"]),
        ],
        [
            buildbuddy_flags("", true),
            buildbuddy_flags("--remote_download_toplevel", true),
            buildbuddy_flags("", false),
        ]
    );
}

#[test]
fn an_rc_or_argument_compression_setting_wins_over_the_injected_one() {
    let policy = Machine::local().key_file().remote_policy("/ws", true);
    assert_eq!(
        remote_flags(&policy, "build", &[]),
        buildbuddy_flags("", false)
    );
    let argument = remote_flags(&policy, "build", &["--noremote_cache_compression"]);
    let rc = Machine::local()
        .key_file()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file("/ws/user.bazelrc", "common --noremote_cache_compression\n")
        .remote_policy("/ws", true);
    let from_rc = remote_flags(&rc, "build", &[]);
    let without = buildbuddy_flags("--remote_cache_compression", false);
    assert_eq!([argument, from_rc], [without.clone(), without]);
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
        policy.remote_cache_read_only = false;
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
                sorted(dx_rc::effective_options(&block.rc_lines, verb, &[])),
                sorted(injected.verb_options(verb, &[])),
                "{user:?} {verb}"
            );
            assert_eq!(
                settled.slot_policy(false).verb_options(verb, &[]),
                Vec::<String>::new(),
                "{user:?} {verb}"
            );
            assert_eq!(
                settled.slot_policy(true).verb_options(verb, &[]),
                remote_flags(&remote, verb, &[]),
                "{user:?} {verb}"
            );
        }
    }
}

fn effective_test_options(policy: &BazelRcPolicy, user: &[String]) -> Vec<String> {
    let mut flags = user.to_vec();
    flags.extend(policy.verb_options("test", user));
    dx_rc::effective_options(&policy.rc_lines, "test", &flags)
}

#[test]
fn verb_options_add_to_user_configs_and_keep_slot_read_only() {
    let machine = Machine::local().file(
        "/ws/.bazelrc",
        "build:cache --remote_cache=grpc://cache.test:9092\nbuild --remote_header=x-team=core\n",
    );
    let user = ["--config=cache".to_owned()];
    let local = effective_test_options(&machine.policy(), &user);
    let mut slot_rc = slot_policy(&machine);
    slot_rc.sandbox_base = None;
    slot_rc.slot_worker_mb = None;
    let slot = effective_test_options(&slot_rc, &user);
    let mut want = vec![
        "--remote_header=x-team=core".to_owned(),
        "--remote_cache=grpc://cache.test:9092".to_owned(),
    ];
    want.extend(cache_and_gc());
    let local_want = want.clone();
    want.extend([
        "--disk_cache_gc_idle_delay=100s".to_owned(),
        "--noremote_upload_local_results".to_owned(),
    ]);
    assert_eq!([local, slot], [local_want, want]);
}
