use std::path::{Path, PathBuf};

use crate::config::{Endpoint, Protocol as Wire};
use crate::fake_cache::{FakeCache, Protocol, Proxy};
use crate::{Key, KeyParts, Store, StoreError, env_digest, inherited_env, reruns_every_test};

const SECRET: &str = "s3cret-header";
const HELPER_SECRET: &str = "h3lper-token";

fn options(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn key(options: &[String], env: &[(String, String)]) -> Key {
    Key::new(&KeyParts {
        baseline: "test linux x86_64",
        bazel_version: "9.0.0",
        env,
        options,
        workspace: "rules_dx",
    })
}

fn blob(len: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_u32;
    core::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state.to_le_bytes()[0]
    })
    .take(len)
    .collect()
}

fn open(cache: &FakeCache, extra: &[&str]) -> Store {
    let mut flags = vec![
        format!("--remote_cache={}", cache.url),
        format!("--remote_header=x-dx-key={SECRET}"),
    ];
    flags.extend(options(extra));
    Store::open(&flags, Path::new(".")).unwrap().unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(&std::env::var("TEST_TMPDIR").unwrap()).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_baseline_round_trips_through_each_protocol() {
    for protocol in [Protocol::Grpc, Protocol::Http] {
        let cache = FakeCache::start(protocol);
        let store = open(&cache, &[]);
        let main = key(&options(&["--compilation_mode=fastbuild"]), &[]);
        assert_eq!(store.get(&main).unwrap(), None, "{protocol:?}");
        let table = blob(3 << 20);
        store.put(&main, &table).unwrap();
        assert_eq!(
            store.get(&main).unwrap(),
            Some(table.clone()),
            "{protocol:?}"
        );
        let other = key(&options(&["--compilation_mode=opt"]), &[]);
        assert_eq!(store.get(&other).unwrap(), None, "{protocol:?}");
        store.put(&main, &[]).unwrap();
        assert_eq!(store.get(&main).unwrap(), Some(Vec::new()), "{protocol:?}");
        let held = cache.lock();
        assert_ne!(held.headers, Vec::new());
        for seen in &held.headers {
            assert_eq!(
                seen.get("x-dx-key").map(String::as_str),
                Some(SECRET),
                "{protocol:?}"
            );
        }
    }
}

#[test]
fn a_dropped_connection_between_calls_or_at_connect_is_not_an_error() {
    let cache = FakeCache::start(Protocol::Grpc);
    let proxy = Proxy::start(&cache);
    let store = Store::open(
        &options(&[&format!("--remote_cache={}", proxy.url)]),
        Path::new("."),
    )
    .unwrap()
    .unwrap();
    let main = key(&[], &[]);
    assert_eq!(store.get(&main).unwrap(), None);
    proxy.sever();
    let table = blob(3 << 20);
    store.put(&main, &table).unwrap();
    proxy.sever();
    assert_eq!(store.get(&main).unwrap(), Some(table.clone()));
    proxy.drop_next(2);
    assert_eq!(store.get(&main).unwrap(), Some(table));
}

#[test]
fn a_cache_that_never_answers_fails_after_the_retries() {
    let cache = FakeCache::start(Protocol::Grpc);
    let proxy = Proxy::start(&cache);
    proxy.drop_next(usize::MAX);
    let store = Store::open(
        &options(&[
            &format!("--remote_cache={}", proxy.url),
            "--remote_retries=1",
        ]),
        Path::new("."),
    )
    .unwrap()
    .unwrap();
    assert!(matches!(
        store.get(&key(&[], &[])),
        Err(StoreError::Remote { .. })
    ));
}

#[test]
fn an_evicted_or_damaged_blob_is_no_baseline_or_an_error() {
    for protocol in [Protocol::Grpc, Protocol::Http] {
        let cache = FakeCache::start(protocol);
        let store = open(&cache, &[]);
        let main = key(&[], &[]);
        store.put(&main, &blob(1024)).unwrap();
        let hash = cache.lock().cas.keys().next().unwrap().clone();
        drop(cache.lock().cas.insert(hash.clone(), blob(1000)));
        assert!(
            matches!(store.get(&main), Err(StoreError::Corrupt { .. })),
            "{protocol:?}"
        );
        drop(cache.lock().cas.remove(&hash));
        assert_eq!(store.get(&main).unwrap(), None, "{protocol:?}");
    }
}

#[test]
fn a_read_only_cache_reads_but_never_writes() {
    for protocol in [Protocol::Grpc, Protocol::Http] {
        let cache = FakeCache::start(protocol);
        let main = key(&[], &[]);
        open(&cache, &[]).put(&main, b"published").unwrap();
        let before = cache.lock().writes;
        for flag in [
            "--noremote_upload_local_results",
            "--remote_upload_local_results=false",
        ] {
            let store = open(&cache, &[flag]);
            assert!(store.read_only(), "{flag}");
            assert_eq!(store.get(&main).unwrap(), Some(b"published".to_vec()));
            assert!(matches!(
                store.put(&main, b"other"),
                Err(StoreError::ReadOnly { .. })
            ));
        }
        assert_eq!(cache.lock().writes, before, "{protocol:?}");
        let blind = open(&cache, &["--noremote_accept_cached"]);
        assert_eq!(blind.get(&main).unwrap(), None);
    }
}

#[test]
fn a_credential_helper_adds_headers_and_errors_never_show_them() {
    let cache = FakeCache::start(Protocol::Grpc);
    let dir = scratch("helper");
    let reply = format!("{{\"headers\":{{\"x-helper-key\":[\"{HELPER_SECRET}\"]}}}}");
    let helper = dx_testing::sidecar_tool(&dir, &reply, "", 0);
    let store = open(
        &cache,
        &[&format!(
            "--credential_helper=127.0.0.1={}",
            helper.display()
        )],
    );
    store.put(&key(&[], &[]), b"x").unwrap();
    let debug = format!("{store:?}");
    assert!(
        !debug.contains(SECRET) && !debug.contains(HELPER_SECRET),
        "{debug}"
    );
    for seen in &cache.lock().headers {
        assert_eq!(
            seen.get("x-helper-key").map(String::as_str),
            Some(HELPER_SECRET)
        );
    }
    let failing = dx_testing::sidecar_tool(&scratch("failing"), &reply, &reply, 3);
    let error = Store::open(
        &options(&[
            &format!("--remote_cache={}", cache.url),
            &format!("--credential_helper={}", failing.display()),
        ]),
        Path::new("."),
    )
    .unwrap_err();
    assert!(matches!(error, StoreError::Credentials { .. }));
    let text = error.to_string();
    assert!(!text.contains(HELPER_SECRET), "{text}");
}

#[test]
fn no_remote_cache_means_no_store() {
    for flags in [
        options(&[]),
        options(&["--remote_cache="]),
        options(&["--remote_cache=grpc://a:1", "--remote_cache="]),
    ] {
        assert!(
            Store::open(&flags, Path::new(".")).unwrap().is_none(),
            "{flags:?}"
        );
    }
}

#[test]
fn endpoints_follow_bazel_flag_rules() {
    let workspace = Path::new("ws");
    let endpoint = |words: &[&str]| Endpoint::from_options(&options(words), workspace);
    let bare = endpoint(&["--remote_executor", "cache.example:443"])
        .unwrap()
        .unwrap();
    assert_eq!(bare.protocol, Wire::Grpc { tls: true });
    assert_eq!(bare.origin, "https://cache.example:443");
    let http = endpoint(&["--remote_cache=https://cache.example/base/"])
        .unwrap()
        .unwrap();
    assert_eq!(http.protocol, Wire::Http);
    assert_eq!(http.origin, "https://cache.example/base");
    for bad in ["unix:///tmp/cache.sock", "https://user:pw@cache.example"] {
        let error = endpoint(&[&format!("--remote_cache={bad}")]).unwrap_err();
        assert!(!error.to_string().contains("pw@"), "{error}");
    }
    let helpers = endpoint(&[
        "--remote_cache=grpcs://eu.cache.example",
        "--credential_helper=/any",
        "--credential_helper=*.cache.example=%workspace%/wild",
        "--credential_helper=other.example=/other",
        "--remote_instance_name=main",
        "--remote_timeout=5s",
        "--remote_retries=2",
    ])
    .unwrap()
    .unwrap();
    assert_eq!(helpers.helper, Some(workspace.join("wild")));
    assert_eq!(helpers.instance_name, "main");
    assert_eq!(helpers.timeout.as_secs(), 5);
    assert_eq!(helpers.retries, 2);
    let exact = endpoint(&[
        "--remote_cache=grpcs://eu.cache.example",
        "--credential_helper=eu.cache.example=/exact",
        "--credential_helper=*.cache.example=/wild",
    ])
    .unwrap()
    .unwrap();
    assert_eq!(exact.helper, Some(PathBuf::from("/exact")));
    assert!(matches!(
        endpoint(&["--remote_cache=grpc://a:1", "--remote_header=novalue"]),
        Err(StoreError::Config { .. })
    ));
}

#[test]
fn keys_ignore_cache_transport_flags_but_not_build_flags() {
    let env = [
        ("B".to_owned(), "2".to_owned()),
        ("A".to_owned(), "1".to_owned()),
    ];
    let reversed = [env[1].clone(), env[0].clone()];
    let publisher = key(
        &options(&[
            "--remote_cache=grpcs://cache.example",
            "--remote_header=x-key=one",
            "--copt=-O2",
        ]),
        &env,
    );
    let reader = key(
        &options(&[
            "--remote_cache",
            "grpcs://other.example",
            "--noremote_upload_local_results",
            "--credential_helper=/h",
            "--copt=-O2",
        ]),
        &reversed,
    );
    assert_eq!(publisher, reader);
    assert_ne!(publisher, key(&options(&["--copt=-O3"]), &env));
    assert_ne!(publisher, key(&options(&["--copt=-O2"]), &[]));
}

#[test]
fn keys_ignore_cache_location_size_and_memory_flags() {
    let small = key(
        &options(&[
            "--repo_contents_cache=/tmp/a",
            "--repo_contents_cache_gc_max_size=40G",
            "--experimental_disk_cache_gc_max_size=20G",
            "--experimental_disk_cache_gc_max_age=7d",
            "--experimental_disk_cache_gc_idle_delay=30s",
            "--experimental_total_worker_memory_limit_mb=4096",
            "--copt=-O2",
        ]),
        &[],
    );
    let large = key(
        &options(&[
            "--repo_contents_cache=/mnt/dx/a",
            "--repo_contents_cache_gc_max_size=41G",
            "--experimental_disk_cache_gc_max_size=21G",
            "--experimental_total_worker_memory_limit_mb=8192",
            "--copt=-O2",
        ]),
        &[],
    );
    assert_eq!(small, large);
    assert_ne!(small, key(&options(&["--copt=-O3"]), &[]));
}

#[test]
fn baselines_travel_compressed() {
    for protocol in [Protocol::Grpc, Protocol::Http] {
        let cache = FakeCache::start(protocol);
        let store = open(&cache, &[]);
        let main = key(&[], &[]);
        let builds = "load(\"//rust:defs.bzl\", \"rust_library\")\n".repeat(50_000);
        store.put(&main, builds.as_bytes()).unwrap();
        let stored: Vec<usize> = cache.lock().cas.values().map(Vec::len).collect();
        assert!(
            stored
                .iter()
                .all(|len| len.saturating_mul(10) < builds.len()),
            "{protocol:?} {stored:?}"
        );
        assert_eq!(store.get(&main).unwrap(), Some(builds.into_bytes()));
    }
}

#[test]
fn inherited_env_reads_only_pass_through_names() {
    let flags = options(&[
        "--action_env=PATH",
        "--repo_env=CC=clang",
        "--test_env",
        "HOME",
        "--action_env=PATH",
        "--host_action_env=CI",
        "--host_action_env=TZ=UTC",
        "--copt=-DPATH",
    ]);
    let get = |name: &str| Some(format!("value of {name}"));
    let names: Vec<String> = inherited_env(&flags, &get)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["CI", "HOME", "PATH"]);
    let changed = |name: &str| (name == "PATH").then(|| "/other".to_owned());
    assert_ne!(
        key(&flags, &inherited_env(&flags, &get)),
        key(&flags, &inherited_env(&flags, &changed))
    );
}

#[test]
fn inherited_env_keeps_digests_of_values_not_the_values() {
    let flags = options(&["--action_env=TOKEN", "--test_env=EMPTY", "--repo_env=UNSET"]);
    let values = |name: &str| match name {
        "TOKEN" => Some("s3cr3t".to_owned()),
        "EMPTY" => Some(String::new()),
        _ => None,
    };
    for (name, digest) in inherited_env(&flags, &values) {
        let value = values(&name);
        assert_eq!(digest, env_digest(value.as_deref()), "{name}");
        assert_ne!(Some(digest), value, "{name}");
    }
    assert_ne!(env_digest(Some("")), env_digest(None));
}

#[test]
fn remote_flags_that_change_action_keys_change_the_baseline_key_and_transport_flags_do_not() {
    let main = key(&options(&["--copt=-O2"]), &[]);
    for (flag, keyed) in [
        ("--remote_instance_name=main", true),
        ("--remote_default_exec_properties=OSFamily=linux", true),
        ("--experimental_remote_scrubbing_config=/ws/scrub.cfg", true),
        ("--experimental_remote_mark_tool_inputs", true),
        ("--remote_cache=grpcs://cache.example", false),
        ("--remote_executor=grpcs://exec.example", false),
        ("--remote_header=x-key=one", false),
        ("--remote_exec_header=x-key=one", false),
        ("--remote_timeout=60", false),
        ("--remote_retries=9", false),
        ("--remote_max_connections=200", false),
        ("--remote_download_toplevel", false),
        ("--noremote_accept_cached", false),
        ("--experimental_remote_cache_eviction_retries=5", false),
        ("--experimental_remote_downloader=grpcs://dl.example", false),
    ] {
        let with = key(&options(&[flag, "--copt=-O2"]), &[]);
        assert_eq!(with != main, keyed, "{flag}");
    }
}

#[test]
fn cached_test_values_that_are_not_a_clear_yes_rerun_every_test() {
    for (flags, every) in [
        (&[][..], false),
        (&["--cache_test_results=auto"][..], false),
        (&["--cache_test_results=yes"][..], false),
        (&["--cache_test_results=Y"][..], false),
        (&["--cache_test_results"][..], false),
        (&["-t"][..], false),
        (&["--cache_test_results=no"][..], true),
        (&["--cache_test_results=n"][..], true),
        (&["--cache_test_results=f"][..], true),
        (&["--cache_test_results=0"][..], true),
        (&["--cache_test_results=sometimes"][..], true),
        (&["--nocache_test_results"][..], true),
        (&["-t-"][..], true),
        (
            &["--nocache_test_results", "--cache_test_results=yes"][..],
            false,
        ),
    ] {
        assert_eq!(
            reruns_every_test(&options(flags)).is_some(),
            every,
            "{flags:?}"
        );
    }
}
