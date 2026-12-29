use super::*;
use dx_env_vars::{BUILDBUDDY_API_KEY, REMOTE_CACHE_OFF};

use dx_testing::http::{GRPC_ACCEPTS, GRPC_REJECTS, grpc_cache, requests};
use std::collections::HashMap;
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const URL: &str = "grpcs://remote.buildbuddy.io";
const HEADER: &str = "x-buildbuddy-api-key";

fn buildbuddy() -> RemoteCache {
    RemoteCache::new(URL.to_owned(), Some(HEADER.to_owned()), false)
}

fn resolve(env: &[(&str, &str)], files: &[(&Path, &str)]) -> RemoteState {
    let env: HashMap<String, String> = env
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    let files: HashMap<PathBuf, String> = files
        .iter()
        .map(|(path, text)| (path.to_path_buf(), (*text).to_owned()))
        .collect();
    RemoteState::resolve(
        buildbuddy(),
        &|name| env.get(name).cloned(),
        &|path| Ok(files.get(path).cloned()),
        || false,
    )
    .expect("state")
}

#[test]
fn endpoints_default_their_port_by_scheme() {
    assert_eq!(
        endpoint("grpcs://remote.buildbuddy.io"),
        Some(("remote.buildbuddy.io".to_owned(), 443))
    );
    assert_eq!(
        endpoint("grpc://cache.local:9092/ns"),
        Some(("cache.local".to_owned(), 9092))
    );
    assert_eq!(endpoint("http://cache"), Some(("cache".to_owned(), 80)));
    assert_eq!(endpoint("grpcs://user:pw@cache"), None);
    assert_eq!(endpoint("cache:9092"), Some(("cache".to_owned(), 9092)));
    assert_eq!(endpoint("unix:/run/cache.sock"), None);
    assert_eq!(endpoint("grpcs://"), None);
    assert_eq!(
        endpoint("grpc://[::1]:9092"),
        Some(("::1".to_owned(), 9092))
    );
    assert_eq!(endpoint("grpc://[::1]"), Some(("::1".to_owned(), 80)));
}

#[test]
fn key_files_live_under_the_user_config_directory() {
    let host = "remote.buildbuddy.io";
    let dx = Path::new("dx").join("remote-cache").join(host);
    let buildbuddy = Path::new("buildbuddy").join("key");
    let xdg = |name: &str| match name {
        "XDG_CONFIG_HOME" => Some("/cfg".to_owned()),
        "HOME" => Some("/home/u".to_owned()),
        _ => None,
    };
    assert_eq!(
        key_files(&xdg, host),
        vec![
            Path::new("/cfg").join(&dx),
            Path::new("/cfg").join(&buildbuddy)
        ]
    );
    let home = |name: &str| (name == "HOME").then(|| "/home/u".to_owned());
    let config = Path::new("/home/u/.config");
    assert_eq!(
        key_files(&home, host),
        vec![config.join(&dx), config.join(&buildbuddy)]
    );
    assert_eq!(
        key_files(&home, "cache.example"),
        vec![config.join("dx").join("remote-cache").join("cache.example")]
    );
    assert_eq!(key_files(&|_| None, host), Vec::<PathBuf>::new());
    assert_eq!(key_envs(host), vec![REMOTE_CACHE_KEY, BUILDBUDDY_API_KEY]);
    assert_eq!(key_envs("cache.example"), vec![REMOTE_CACHE_KEY]);
}

#[test]
fn the_environment_wins_over_the_key_file_and_a_blank_file_counts_as_missing() {
    let config = Path::new("/home/u").join(".config");
    let file = config
        .join("dx")
        .join("remote-cache")
        .join("remote.buildbuddy.io");
    let file = file.as_path();
    let buildbuddy_file = config.join("buildbuddy").join("key");
    let buildbuddy_file = buildbuddy_file.as_path();
    let home = ("HOME", "/home/u");
    assert_eq!(
        resolve(&[home, (REMOTE_CACHE_KEY, "k3y")], &[(file, "other\n")]).status,
        RemoteStatus::Active(Credential::Env(REMOTE_CACHE_KEY))
    );
    assert_eq!(
        resolve(&[home, (BUILDBUDDY_API_KEY, "k3y")], &[(file, "other\n")]).status,
        RemoteStatus::Active(Credential::Env(BUILDBUDDY_API_KEY))
    );
    assert_eq!(
        resolve(&[home], &[(file, "k3y\n"), (buildbuddy_file, "other")]).status,
        RemoteStatus::Active(Credential::File(file.to_path_buf()))
    );
    assert_eq!(
        resolve(&[home], &[(buildbuddy_file, "k3y")]).status,
        RemoteStatus::Active(Credential::File(buildbuddy_file.to_path_buf()))
    );
    let missing = resolve(&[home], &[(file, "\n")]);
    assert_eq!(
        missing.status,
        RemoteStatus::MissingKey(Some(file.to_path_buf()))
    );
    let gap = missing.gap().expect("gap");
    assert!(
        gap.contains(REMOTE_CACHE_KEY) && gap.contains(&file.display().to_string()),
        "{gap}"
    );
    assert_eq!(
        resolve(
            &[home, (REMOTE_CACHE_OFF, "1"), (REMOTE_CACHE_KEY, "k3y")],
            &[]
        )
        .status,
        RemoteStatus::TurnedOff
    );
    for (header, want) in [
        (None, Credential::NotNeeded),
        (Some(HEADER.to_owned()), Credential::RcFiles),
    ] {
        let mut state = RemoteState::resolve(
            RemoteCache::new(URL.to_owned(), header, false),
            &|_| None,
            &|_| Ok(None),
            || true,
        )
        .expect("state");
        assert_eq!(state.status, RemoteStatus::Active(want));
        state.ensure_helper(None).expect("no helper is needed");
        assert_eq!(state.helper, None);
    }
    assert!(
        resolve(&[home, (REMOTE_CACHE_KEY, "k3y")], &[])
            .ensure_helper(None)
            .is_err()
    );
}

#[test]
fn the_helper_script_reads_the_variables_then_the_key_files_and_holds_no_key() {
    let file = PathBuf::from("/home/u/.config/dx/remote-cache/it's");
    let envs = [REMOTE_CACHE_KEY, BUILDBUDDY_API_KEY];
    let posix = helper_script(HEADER, &envs, core::slice::from_ref(&file), Os::Linux);
    assert!(posix.starts_with("#!/bin/sh\n"), "{posix}");
    let dx_env = posix.find("${DX_REMOTE_CACHE_KEY:-}").expect("dx variable");
    let buildbuddy_env = posix
        .find("${BUILDBUDDY_API_KEY:-}")
        .expect("vendor variable");
    assert!(dx_env < buildbuddy_env, "{posix}");
    assert!(
        posix.contains("'/home/u/.config/dx/remote-cache/it'\\''s'"),
        "{posix}"
    );
    assert!(posix.contains("x-buildbuddy-api-key"), "{posix}");
    let windows = helper_script(HEADER, &envs, &[file], Os::Windows);
    assert!(windows.contains("set /p key=<"), "{windows}");
    assert!(windows.contains("%DX_REMOTE_CACHE_KEY%"), "{windows}");
}

#[test]
fn the_written_helper_prints_the_header_bazel_reads() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-remote-helper-");
    let key = scratch.path().join("key");
    fs::write(&key, "fr0m-file\n").unwrap();
    let mut state = resolve(&[], &[]);
    state.status = RemoteStatus::Active(Credential::File(key.clone()));
    state.key_files = vec![scratch.path().join("missing"), key];
    state.ensure_helper(Some(scratch.path())).unwrap();
    let helper = state.helper.clone().expect("helper");
    assert!(helper.starts_with(scratch.path()));
    let run = |env: &[(&str, &str)]| {
        let mut command = Command::new(&helper);
        let command = command
            .env_remove(REMOTE_CACHE_KEY)
            .env_remove(BUILDBUDDY_API_KEY)
            .envs(env.iter().copied());
        let done = dx_testing::run_command(command).unwrap();
        assert!(done.status.success());
        done.stdout.replace("\r\n", "\n")
    };
    assert_eq!(
        run(&[]),
        "{\"headers\":{\"x-buildbuddy-api-key\":[\"fr0m-file\"]}}\n"
    );
    assert_eq!(
        run(&[(REMOTE_CACHE_KEY, "fr0m-env")]),
        "{\"headers\":{\"x-buildbuddy-api-key\":[\"fr0m-env\"]}}\n"
    );
    assert_eq!(
        run(&[(BUILDBUDDY_API_KEY, "fr0m-vendor")]),
        "{\"headers\":{\"x-buildbuddy-api-key\":[\"fr0m-vendor\"]}}\n"
    );
    let options = state.options(&|_| false);
    assert!(options.contains(&format!(
        "--credential_helper=remote.buildbuddy.io={}",
        helper.display()
    )));
}

#[cfg(unix)]
#[test]
fn the_helper_reads_the_key_file_without_any_program_on_the_path() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-remote-helper-path-");
    let key = scratch.path().join("it's a key");
    let mut state = resolve(&[], &[]);
    state.status = RemoteStatus::Active(Credential::File(key.clone()));
    state.key_files = vec![key.clone()];
    state.ensure_helper(Some(scratch.path())).unwrap();
    let helper = state.helper.expect("helper");
    for (content, want) in [
        ("dummy", "dummy"),
        ("dummy\r\n", "dummy"),
        (" \t\r\n\x0b\x0cdu m\tm\ny\x0b1\x0c2 \r\n 3 ", "dummy123"),
        ("*\\n?\n", "*\\n?"),
        (" \n\t", ""),
        ("", ""),
    ] {
        fs::write(&key, content).unwrap();
        let mut command = Command::new(&helper);
        let command = command
            .current_dir(scratch.path())
            .env_clear()
            .env("PATH", "");
        let done = dx_testing::run_command(command).unwrap();
        assert!(done.status.success(), "{content:?}: {}", done.stderr);
        assert_eq!(
            done.stdout,
            format!("{{\"headers\":{{\"{HEADER}\":[\"{want}\"]}}}}\n"),
            "{content:?}"
        );
        assert_eq!(done.stderr, "", "{content:?}");
    }
}

#[test]
fn reachability_is_asked_every_time() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut state = resolve(&[], &[]);
    state.host = "127.0.0.1".to_owned();
    let listening = listener.local_addr().unwrap();
    let client = TcpStream::connect(listening).unwrap();
    let not_listening = client.local_addr().unwrap();
    for (address, reachable) in [
        (not_listening, false),
        (listening, true),
        (not_listening, false),
    ] {
        state.port = address.port();
        assert_eq!(state.reachable(), reachable, "{address}");
    }
}

fn keyed_state(port: u16) -> RemoteState {
    let cache = RemoteCache::new(
        format!("grpc://127.0.0.1:{port}"),
        Some(HEADER.to_owned()),
        false,
    );
    let env = |name: &str| (name == REMOTE_CACHE_KEY).then(|| "k3y".to_owned());
    RemoteState::resolve(cache, &env, &|_| Ok(None), || false).expect("state")
}

fn checked(port: u16, key: &str) -> RemoteState {
    let mut state = keyed_state(port);
    state.check_key(&|_| Some(key.to_owned()), &|_| None);
    state
}

#[test]
fn only_an_answer_that_refuses_the_key_rejects_it() {
    let rejected = RemoteStatus::RejectedKey(Credential::Env(REMOTE_CACHE_KEY));
    let active = RemoteStatus::Active(Credential::Env(REMOTE_CACHE_KEY));
    for (head, status, accepted) in [
        (GRPC_ACCEPTS, &active, true),
        (GRPC_REJECTS, &rejected, false),
        (
            "200 OK\r\nContent-Type: application/grpc\r\ngrpc-status: 7",
            &rejected,
            false,
        ),
        ("401 Unauthorized", &rejected, false),
        (
            "200 OK\r\nContent-Type: application/grpc\r\ngrpc-status: 14",
            &active,
            false,
        ),
        ("200 OK\r\nContent-Type: text/html", &active, false),
        ("403 Forbidden", &active, false),
        ("503 Service Unavailable", &active, false),
    ] {
        let (port, _log) = grpc_cache(move |_| head).unwrap();
        let state = checked(port, "k3y");
        assert_eq!(
            (&state.status, state.key_accepted),
            (status, accepted),
            "{head}"
        );
    }
    let silent = checked(0, "k3y");
    assert_eq!((&silent.status, silent.key_accepted), (&active, false));
}

#[test]
fn a_key_is_asked_about_every_time() {
    let answers = Arc::new(AtomicUsize::new(0));
    let asked = Arc::clone(&answers);
    let (port, log) = grpc_cache(move |_| {
        if asked.fetch_add(1, Ordering::SeqCst) == 0 {
            GRPC_REJECTS
        } else {
            GRPC_ACCEPTS
        }
    })
    .unwrap();
    let active = || checked(port, "k3y").active();
    assert_eq!([active(), active()], [false, true]);
    assert_eq!(requests(&log).len(), 2);
}

#[test]
fn a_rejected_key_names_its_place_and_the_fix_but_not_the_key() {
    let (port, _log) = grpc_cache(|_| GRPC_REJECTS).unwrap();
    let path = Path::new("/home/u/key");
    let url = format!("grpc://127.0.0.1:{port}");
    for (credential, want) in [
        (
            Credential::Env(BUILDBUDDY_API_KEY),
            "it rejected the key from BUILDBUDDY_API_KEY; set BUILDBUDDY_API_KEY to a working key"
                .to_owned(),
        ),
        (
            Credential::File(path.to_path_buf()),
            format!(
                "it rejected the key from {}; write a working key to that file",
                path.display()
            ),
        ),
    ] {
        let mut state = keyed_state(port);
        state.status = RemoteStatus::Active(credential);
        let key = || Some("s3cr3t\n".to_owned());
        state.check_key(&|_| key().map(|text| text.trim().to_owned()), &|_| key());
        assert_eq!(
            state.gap(),
            Some(format!("remote cache {url} is off: {want}"))
        );
    }
}

#[test]
fn a_cache_that_is_off_or_needs_no_key_of_ours_is_not_asked() {
    let (port, log) = grpc_cache(|_| GRPC_REJECTS).unwrap();
    for status in [
        RemoteStatus::Active(Credential::NotNeeded),
        RemoteStatus::Active(Credential::RcFiles),
        RemoteStatus::MissingKey(None),
        RemoteStatus::TurnedOff,
    ] {
        let mut state = keyed_state(port);
        state.status = status.clone();
        state.check_key(&|_| Some("k3y".to_owned()), &|_| None);
        assert_eq!(state.status, status);
    }
    assert_eq!(requests(&log), Vec::<String>::new());
}
