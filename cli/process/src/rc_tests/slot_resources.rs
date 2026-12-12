use super::{LANE, SLOT_MEMORY};
use crate::rc::{BazelRcPolicy, WORKER_LIMIT_FLAG, user_worker_limit_mb};
use crate::{slot_pool, startup_argv_with};
use std::path::Path;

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
        .verb_options(verb, &tokens)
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
