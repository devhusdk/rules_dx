use super::{LANE, Machine, NESTED_RC, cache_and_gc};
use crate::rc::{BazelRcPolicy, RESOURCE_VERBS, RemoteSetup, flag_values};
use crate::remote_cache::{Credential, RemoteProblem, RemoteState, RemoteStatus};
use crate::startup_argv_with;
use dx_error::DxError;
use std::fs;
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

fn buildbuddy_header() -> Result<Option<String>, DxError> {
    Ok(Some("x-buildbuddy-api-key".to_owned()))
}

const KEYLESS_HELPERS: RemoteSetup<'static> =
    RemoteSetup::new(&[], &|_, _| false, &buildbuddy_header);

fn add_helper(policy: &mut BazelRcPolicy) {
    if let Ok(Some(state)) = policy.remote.as_mut() {
        state.helper = Some(PathBuf::from("/xdg/helper.sh"));
    }
}

fn state(policy: &BazelRcPolicy) -> Option<&RemoteState> {
    policy.remote.as_ref().expect("remote").as_ref()
}

fn remote_off() -> [&'static str; 1] {
    ["--remote_cache="]
}

impl Machine {
    fn key_file(self) -> Self {
        let path = buildbuddy_key_file();
        let mut machine = self;
        drop(machine.files.insert(path, "k3y\n".to_owned()));
        machine
    }

    fn read_naming_buildbuddy(&self, workspace: &Path, path: &Path) -> Option<String> {
        let text = self.files.get(path).cloned();
        if path != workspace.join(".bazelrc") {
            return text;
        }
        let own = text.unwrap_or_default();
        Some(format!("common --remote_cache={BUILDBUDDY}\n{own}"))
    }

    fn remote_policy(&self, workspace: &str) -> BazelRcPolicy {
        let env_get = |name: &str| self.env.get(name).cloned();
        let read = |path: &Path| self.read_naming_buildbuddy(Path::new(workspace), path);
        let mut policy = BazelRcPolicy::from_env(&env_get, Path::new(workspace), &read);
        policy.use_remote_cache(&KEYLESS_HELPERS, &env_get, &|path| Ok(read(path)));
        add_helper(&mut policy);
        policy
    }

    fn own_policy(&self, setup: &RemoteSetup<'_>) -> BazelRcPolicy {
        let env_get = |name: &str| self.env.get(name).cloned();
        let read = |path: &Path| self.files.get(path).cloned();
        let mut policy = BazelRcPolicy::from_env(&env_get, Path::new("/ws"), &read);
        policy.use_remote_cache(setup, &env_get, &|path| Ok(read(path)));
        add_helper(&mut policy);
        policy
    }
}

fn remote_flags(policy: &BazelRcPolicy, verb: &str, user: &[&str]) -> Vec<String> {
    let user: Vec<String> = user.iter().map(|flag| (*flag).to_owned()).collect();
    let mut options = policy.verb_options(verb, &user);
    options.extend(policy.remote_cache_off(verb, &user));
    options
        .into_iter()
        .filter(|option| {
            option.starts_with("--remote")
                || option.starts_with("--config")
                || option.starts_with("--credential_helper")
                || option.starts_with("--noremote")
                || option.starts_with("--incompatible_remote")
                || option.starts_with("--experimental_fetch_all_coverage")
        })
        .collect()
}

fn buildbuddy_flags(without: &str) -> Vec<String> {
    let mut flags = vec![
        "--remote_cache_compression".to_owned(),
        "--remote_local_fallback".to_owned(),
        "--incompatible_remote_local_fallback_for_remote_cache".to_owned(),
        "--remote_download_toplevel".to_owned(),
        "--credential_helper=remote.buildbuddy.io=/xdg/helper.sh".to_owned(),
    ];
    flags.retain(|flag| flag != without);
    flags
}

#[test]
fn a_machine_key_file_turns_the_cache_on_in_every_checkout_and_slot() {
    let machine = Machine::local().key_file();
    let want = buildbuddy_flags("");
    for workspace in ["/ws", "/home/u/.cache/dx/worktrees/ws/7"] {
        let policy = machine.remote_policy(workspace);
        assert_eq!(remote_flags(&policy, "build", &[]), want, "{workspace}");
        assert_eq!(policy.remote_cache_gap("build", &[]), None, "{workspace}");
        assert!(
            matches!(
                state(&policy).map(|remote| &remote.status),
                Some(RemoteStatus::Active(Credential::File(path)))
                    if *path == buildbuddy_key_file()
            ),
            "{workspace}"
        );
    }
    assert_eq!(
        remote_flags(&machine.remote_policy("/ws"), "query", &[]),
        Vec::<String>::new()
    );
}

#[test]
fn the_key_variable_turns_the_cache_on_without_a_key_file() {
    let policy = Machine::local()
        .env("DX_REMOTE_CACHE_KEY", "k3y")
        .remote_policy("/ws");
    assert_eq!(remote_flags(&policy, "test", &[]), buildbuddy_flags(""));
    assert!(matches!(
        state(&policy).map(|remote| &remote.status),
        Some(RemoteStatus::Active(Credential::Env("DX_REMOTE_CACHE_KEY")))
    ));
}

#[test]
fn an_existing_buildbuddy_key_turns_the_cache_on() {
    let from_file = Machine::local()
        .file("/home/u/.config/buildbuddy/key", "k3y")
        .remote_policy("/ws");
    assert_eq!(remote_flags(&from_file, "build", &[]), buildbuddy_flags(""));
    let from_env = Machine::local()
        .env("BUILDBUDDY_API_KEY", "k3y")
        .remote_policy("/ws");
    assert_eq!(remote_flags(&from_env, "build", &[]), buildbuddy_flags(""));
}

#[test]
fn without_a_key_the_cache_is_turned_off_and_the_gap_names_the_fix() {
    let policy = Machine::local().remote_policy("/ws");
    assert_eq!(remote_flags(&policy, "build", &[]), remote_off());
    let gap = policy.remote_cache_gap("build", &[]).expect("gap");
    assert_eq!(
        gap,
        format!(
            "remote cache {BUILDBUDDY} is off: no key found; set DX_REMOTE_CACHE_KEY or write the key to {}",
            buildbuddy_key_file().display()
        )
    );
    let off = Machine::local()
        .key_file()
        .env("DX_REMOTE_CACHE_OFF", "1")
        .remote_policy("/ws");
    assert_eq!(remote_flags(&off, "build", &[]), remote_off());
    assert_eq!(off.remote_cache_gap("build", &[]), None);
}

#[test]
fn a_cache_that_is_off_takes_the_remote_downloader_with_it() {
    let machine = Machine::local().file(
        "/ws/.bazelrc",
        "common --remote_downloader=grpcs://remote.buildbuddy.io\n",
    );
    assert_eq!(
        remote_flags(&machine.remote_policy("/ws"), "build", &[]),
        ["--remote_cache=", "--remote_downloader="]
    );
    assert_eq!(
        remote_flags(&machine.key_file().remote_policy("/ws"), "build", &[]),
        buildbuddy_flags("")
    );
}

fn cache_address(policy: &BazelRcPolicy, user: &[&str]) -> Option<String> {
    let user: Vec<String> = user.iter().map(|flag| (*flag).to_owned()).collect();
    let argv = policy.command_with(&[], "build", &user);
    let verb = argv.iter().position(|arg| arg == "build").expect("verb");
    let options = dx_rc::effective_options(&policy.rc_lines, "build", &argv[verb + 1..]);
    flag_values(&options, "--remote_cache").pop()
}

const NAMED_CONFIG: &str = "common:bb --remote_cache=grpcs://remote.buildbuddy.io\ncommon:dx_remote_cache --config=bb\ntry-import %workspace%/user.bazelrc\n";

#[test]
fn a_key_alone_turns_on_the_cache_that_only_a_config_names() {
    let keyless = Machine::local().file("/ws/.bazelrc", NAMED_CONFIG);
    let policy = keyless.own_policy(&KEYLESS_HELPERS);
    assert_eq!(cache_address(&policy, &[]), None);
    let gap = policy.remote_cache_gap("build", &[]).expect("gap");
    assert!(gap.contains("no key found"), "{gap}");

    let keyed = keyless.key_file();
    let on = keyed.own_policy(&KEYLESS_HELPERS);
    let mut want = vec!["--config=dx_remote_cache".to_owned()];
    want.extend(buildbuddy_flags(""));
    assert_eq!(remote_flags(&on, "build", &[]), want);
    assert_eq!(cache_address(&on, &[]).as_deref(), Some(BUILDBUDDY));
    assert_eq!(on.remote_cache_gap("build", &[]), None);
    assert_eq!(
        cache_address(&on, &["--remote_cache=grpc://mine:9092"]).as_deref(),
        Some("grpc://mine:9092")
    );
    let personal = |user: &str| {
        Machine::local()
            .key_file()
            .file("/ws/.bazelrc", NAMED_CONFIG)
            .file("/ws/user.bazelrc", user)
            .own_policy(&KEYLESS_HELPERS)
    };
    for (user, address) in [
        ("common --remote_cache=\n", ""),
        ("common --config=bb\n", BUILDBUDDY),
    ] {
        let own = personal(user);
        assert_eq!(cache_address(&own, &[]).as_deref(), Some(address), "{user}");
        assert_eq!(own.remote_cache_gap("build", &[]), None, "{user}");
    }
}

#[test]
fn a_key_only_the_rc_files_hold_reads_the_cache_dx_turns_on_without_uploading() {
    const UPLOAD: &str = "--remote_upload_local_results";
    const NO_UPLOAD: &str = "--noremote_upload_local_results";
    let setup = RemoteSetup::new(&[], &|_, _| true, &buildbuddy_header);
    let uploads = |machine: &Machine, rc: &str, user: &[&str]| {
        let named = Machine::local().file(
            "/ws/.bazelrc",
            &format!("common --credential_helper=/mine.sh\n{rc}{NAMED_CONFIG}"),
        );
        let files = machine.files.clone().into_iter().chain(named.files);
        let policy = Machine {
            env: machine.env.clone(),
            files: files.collect(),
        }
        .own_policy(&setup);
        assert_eq!(cache_address(&policy, user).as_deref(), Some(BUILDBUDDY));
        !remote_flags(&policy, "build", user).contains(&NO_UPLOAD.to_owned())
    };
    let plain = Machine::local();
    assert!(!uploads(&plain, "", &[]));
    assert!(uploads(&plain, "", &[UPLOAD]));
    assert!(uploads(&plain, &format!("common {UPLOAD}\n"), &[]));
    assert!(uploads(&plain, "common --config=bb\n", &[]));
    assert!(uploads(&Machine::local().key_file(), "", &[]));
}

#[test]
fn a_config_on_the_command_line_uses_the_key_file_and_is_off_without_a_key() {
    let options = ["--config=bb".to_owned()];
    let setup = RemoteSetup::new(&options, &|_, _| false, &buildbuddy_header);
    let rc = format!("common:bb --remote_cache={BUILDBUDDY}\n");
    let keyless = Machine::local().file("/ws/.bazelrc", &rc);
    let off = keyless.own_policy(&setup);
    assert_eq!(
        cache_address(&off, &["--config=bb"]).as_deref(),
        Some(""),
        "the config must not turn the cache on again"
    );
    assert!(off.remote_cache_gap("build", &options).is_some());
    let on = keyless.key_file().own_policy(&setup);
    assert_eq!(
        remote_flags(&on, "build", &["--config=bb"]),
        buildbuddy_flags("")
    );
    assert_eq!(
        cache_address(&on, &["--config=bb"]).as_deref(),
        Some(BUILDBUDDY)
    );
}

#[test]
fn a_remote_cache_from_the_command_line_wins() {
    let policy = Machine::local().remote_policy("/ws");
    let named = format!("--remote_cache={BUILDBUDDY}");
    for user in [
        "--remote_cache=",
        "--remote_cache=grpc://other:9092",
        &named,
    ] {
        assert_eq!(
            remote_flags(&policy, "build", &[user]),
            Vec::<String>::new(),
            "{user}"
        );
        assert_eq!(policy.remote_cache_gap("build", &[user.to_owned()]), None);
    }
}

#[test]
fn dx_uses_the_address_the_rc_files_end_up_with() {
    let resolved = |rc: &str| {
        let policy = Machine::local()
            .file("/ws/.bazelrc", rc)
            .remote_policy("/ws");
        state(&policy).map(|remote| (remote.cache.url.clone(), remote.port))
    };
    assert_eq!(
        resolved("common:mine --remote_cache=cache.example\ncommon --config=mine\n"),
        Some(("cache.example".to_owned(), 443))
    );
    assert_eq!(resolved("common --remote_cache=\n"), None);
}

#[test]
fn credentials_from_the_rc_files_keep_the_cache_on_only_when_they_hold_a_key() {
    let helper_has_key = |helper: &str, host: &str| {
        assert_eq!(host, "remote.buildbuddy.io");
        assert!(helper != "/other.sh", "a helper of another host");
        helper == "/mine.sh"
    };
    let setup = RemoteSetup::new(&[], &helper_has_key, &buildbuddy_header);
    for (rc, on) in [
        ("--credential_helper=remote.buildbuddy.io=/mine.sh", true),
        ("--credential_helper=remote.buildbuddy.io=/empty.sh", false),
        ("--credential_helper=*.buildbuddy.io=/mine.sh", true),
        ("--credential_helper=/mine.sh", true),
        ("--credential_helper=/empty.sh", false),
        (
            "--credential_helper=remote.buildbuddy.io=/mine.sh --credential_helper=*.buildbuddy.io=/empty.sh --credential_helper=/empty.sh",
            true,
        ),
        (
            "--credential_helper=*.buildbuddy.io=/mine.sh --credential_helper=*.io=/empty.sh",
            true,
        ),
        (
            "--credential_helper=/mine.sh --credential_helper=/empty.sh",
            false,
        ),
        ("--credential_helper=registry.example=/other.sh", false),
        ("--credential_helper=*.uddy.io=/other.sh", false),
        ("--remote_header=X-BuildBuddy-Api-Key=mine", true),
        ("--remote_header=x-buildbuddy-api-key=", false),
        ("--remote_header=x-team=core", false),
    ] {
        let policy = Machine::local()
            .file(
                "/ws/.bazelrc",
                &format!("common --remote_cache={BUILDBUDDY}\ncommon {rc}\n"),
            )
            .own_policy(&setup);
        assert_eq!(state(&policy).map(RemoteState::active), Some(on), "{rc}");
        assert_eq!(policy.remote_cache_gap("build", &[]).is_none(), on, "{rc}");
        assert_eq!(
            cache_address(&policy, &[]).as_deref(),
            Some(if on { BUILDBUDDY } else { "" }),
            "{rc}"
        );
    }
}

#[test]
fn settings_dx_cannot_read_leave_the_remote_cache_to_bazel_and_say_so() {
    let unreadable = || Err(DxError::failure("unreadable"));
    let policy = Machine::local()
        .key_file()
        .file("/ws/.bazelrc", NAMED_CONFIG)
        .own_policy(&RemoteSetup::new(&[], &|_, _| false, &unreadable));
    assert_eq!(policy.remote, Err(RemoteProblem::Settings));
    assert_eq!(remote_flags(&policy, "build", &[]), Vec::<String>::new());
    assert!(policy.remote_cache_gap("build", &[]).is_some());
}

#[test]
fn user_download_modes_shape_the_flags() {
    let policy = Machine::local().key_file().remote_policy("/ws");
    assert_eq!(
        remote_flags(&policy, "coverage", &[]),
        remote_flags(&policy, "test", &[])
    );
    assert_eq!(
        remote_flags(&policy, "build", &["--remote_download_minimal"]),
        buildbuddy_flags("--remote_download_toplevel")
    );
}

#[test]
fn an_rc_or_argument_compression_setting_wins_over_the_injected_one() {
    let policy = Machine::local().key_file().remote_policy("/ws");
    assert_eq!(remote_flags(&policy, "build", &[]), buildbuddy_flags(""));
    let argument = remote_flags(&policy, "build", &["--noremote_cache_compression"]);
    let rc = Machine::local()
        .key_file()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file("/ws/user.bazelrc", "common --noremote_cache_compression\n")
        .remote_policy("/ws");
    let from_rc = remote_flags(&rc, "build", &[]);
    let without = buildbuddy_flags("--remote_cache_compression");
    assert_eq!([argument, from_rc], [without.clone(), without]);
}

#[test]
fn nested_bazel_tests_never_use_the_remote_cache() {
    let policy = Machine::local()
        .key_file()
        .env("BAZEL_TEST", "1")
        .remote_policy("/ws");
    assert_eq!(policy.remote, Ok(None));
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
        let read = |path: &Path| {
            if remote {
                self.read_naming_buildbuddy(Path::new("/ws"), path)
            } else {
                self.files.get(path).cloned()
            }
        };
        let mut policy = BazelRcPolicy::from_env_in(&env_get, Path::new("/ws"), &read, Some(LANE));
        if remote {
            policy.use_remote_cache(&KEYLESS_HELPERS, &env_get, &|path| Ok(read(path)));
        }
        add_helper(&mut policy);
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

fn nested_rc_after(policy: BazelRcPolicy, before: Option<&str>, clear: bool) -> Option<String> {
    let scratch = dx_test_scratch::tempdir("dx-rc-remote-");
    let rc = scratch.path().join("remote.bazelrc");
    if let Some(text) = before {
        fs::write(&rc, text).unwrap();
    }
    BazelRcPolicy {
        nested_remote_root: Some(scratch.path().to_path_buf()),
        ..policy
    }
    .write_nested_remote_rc(clear);
    fs::read_to_string(&rc).ok()
}

#[test]
fn nested_tests_get_the_remote_cache_when_a_file_holds_the_key() {
    let policy = Machine::local().key_file().remote_policy("/ws");
    let expected = format!(
        "common --remote_cache={BUILDBUDDY}\ncommon --credential_helper=remote.buildbuddy.io=/xdg/helper.sh\n"
    );
    assert_eq!(
        nested_rc_after(policy.clone(), None, true).as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(nested_rc_after(policy, Some("old"), false), Some(expected));
}

#[test]
fn nested_tests_get_a_remote_cache_that_needs_no_key() {
    let mut policy = Machine::local().remote_policy("/ws");
    if let Ok(Some(state)) = policy.remote.as_mut() {
        state.status = RemoteStatus::Active(Credential::NotNeeded);
        state.helper = None;
    }
    assert_eq!(
        nested_rc_after(policy, None, true),
        Some(format!("common --remote_cache={BUILDBUDDY}\n"))
    );
}

#[test]
fn nested_tests_lose_the_remote_cache_without_losing_the_rc_file() {
    let own_key = RemoteSetup::new(&[], &|_, _| true, &buildbuddy_header);
    let rc_key = Machine::local()
        .file(
            "/ws/.bazelrc",
            &format!("common --remote_cache={BUILDBUDDY}\ncommon --credential_helper=/mine.sh\n"),
        )
        .own_policy(&own_key);
    assert_eq!(
        state(&rc_key).map(|remote| &remote.status),
        Some(&RemoteStatus::Active(Credential::RcFiles))
    );
    for policy in [
        rc_key,
        Machine::local().policy(),
        Machine::local().remote_policy("/ws"),
        Machine::local()
            .env("DX_REMOTE_CACHE_KEY", "k3y")
            .remote_policy("/ws"),
        Machine::local()
            .key_file()
            .env("DX_REMOTE_CACHE_OFF", "1")
            .remote_policy("/ws"),
    ] {
        let old = "common --remote_cache=old\n";
        for (clear, after) in [(true, ""), (false, old)] {
            assert_eq!(
                nested_rc_after(policy.clone(), Some(old), clear).as_deref(),
                Some(after)
            );
        }
        assert_eq!(nested_rc_after(policy, None, true), None);
    }
}

#[test]
fn nested_tests_get_a_helper_that_answers_without_the_environment() {
    let named = ["--credential_helper=/ci/helper.sh".to_owned()];
    let resolve = |helper: &str, host: &str| {
        assert_eq!(host, "remote.buildbuddy.io");
        (helper == "/ci/helper.sh").then(|| PathBuf::from(helper))
    };
    let setup = RemoteSetup::new(&named, &|_, _| true, &buildbuddy_header);
    let rc = format!("{NESTED_RC}common --remote_cache={BUILDBUDDY}\n");
    let local = || Machine::local().file("/ws/.bazelrc", &rc);
    let lines = format!(
        "common --remote_cache={BUILDBUDDY}\ncommon --credential_helper=remote.buildbuddy.io=/ci/helper.sh\n"
    );
    let uploads = format!("{lines}common --remote_upload_local_results\n");
    let by_env = local().env("BUILDBUDDY_API_KEY", "k3y");
    let read_only = by_env
        .env("CI", "true")
        .env("DX_REMOTE_CACHE_READ_ONLY", "1");
    let in_ci = local().env("BUILDBUDDY_API_KEY", "k3y").env("CI", "true");
    let with_env_key = local().env("BUILDBUDDY_API_KEY", "k3y");
    for (machine, want) in [
        (local(), &lines),
        (with_env_key, &lines),
        (in_ci, &uploads),
        (read_only, &lines),
    ] {
        let without = machine.own_policy(&setup);
        assert_eq!(nested_rc_after(without, None, true), None);
        let policy = machine.own_policy(&setup.with_nested_helper(&resolve));
        assert_eq!(nested_rc_after(policy, None, false).as_ref(), Some(want));
        let refused = machine.own_policy(&setup.with_nested_helper(&|_, _| None));
        assert_eq!(nested_rc_after(refused, None, true), None);
    }
}
