use super::*;

use std::collections::HashMap;
use std::net::TcpListener;
use std::process::Command;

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
        &|path| files.get(path).cloned(),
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
    assert_eq!(key_envs(host), vec![KEY_ENV, BUILDBUDDY_KEY_ENV]);
    assert_eq!(key_envs("cache.example"), vec![KEY_ENV]);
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
        resolve(&[home, (KEY_ENV, "k3y")], &[(file, "other\n")]).status,
        RemoteStatus::Active(Credential::Env(KEY_ENV))
    );
    assert_eq!(
        resolve(&[home, (BUILDBUDDY_KEY_ENV, "k3y")], &[(file, "other\n")]).status,
        RemoteStatus::Active(Credential::Env(BUILDBUDDY_KEY_ENV))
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
        gap.contains(KEY_ENV) && gap.contains(&file.display().to_string()),
        "{gap}"
    );
    assert_eq!(
        resolve(&[home, (SWITCH_ENV, "off"), (KEY_ENV, "k3y")], &[]).status,
        RemoteStatus::TurnedOff
    );
    for (header, want) in [
        (None, Credential::NotNeeded),
        (Some(HEADER.to_owned()), Credential::RcFiles),
    ] {
        let mut state = RemoteState::resolve(
            RemoteCache::new(URL.to_owned(), header, false),
            &|_| None,
            &|_| None,
            || true,
        )
        .expect("state");
        assert_eq!(state.status, RemoteStatus::Active(want));
        state.ensure_helper(None).expect("no helper is needed");
        assert_eq!(state.helper, None);
    }
    assert!(
        resolve(&[home, (KEY_ENV, "k3y")], &[])
            .ensure_helper(None)
            .is_err()
    );
}

#[test]
fn the_helper_script_reads_the_variables_then_the_key_files_and_holds_no_key() {
    let file = PathBuf::from("/home/u/.config/dx/remote-cache/it's");
    let envs = [KEY_ENV, BUILDBUDDY_KEY_ENV];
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
            .env_remove(KEY_ENV)
            .env_remove(BUILDBUDDY_KEY_ENV)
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
        run(&[(KEY_ENV, "fr0m-env")]),
        "{\"headers\":{\"x-buildbuddy-api-key\":[\"fr0m-env\"]}}\n"
    );
    assert_eq!(
        run(&[(BUILDBUDDY_KEY_ENV, "fr0m-vendor")]),
        "{\"headers\":{\"x-buildbuddy-api-key\":[\"fr0m-vendor\"]}}\n"
    );
    let options = state.options(&|_| false);
    assert!(options.contains(&format!(
        "--credential_helper=remote.buildbuddy.io={}",
        helper.display()
    )));
}

#[test]
fn reachability_is_checked_once_and_remembered() {
    let scratch = dx_test_scratch::tempdir("dx-remote-reach-");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut state = resolve(&[], &[]);
    state.host = "127.0.0.1".to_owned();
    state.port = port;
    assert!(state.reachable(Some(scratch.path())));
    drop(listener);
    assert!(state.reachable(Some(scratch.path())), "remembered");
    state.port = 0;
    assert!(!state.reachable(None), "a port nothing can listen on");
}

#[test]
fn an_old_reachability_answer_is_asked_again() {
    let scratch = dx_test_scratch::tempdir("dx-remote-reach-");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut state = resolve(&[], &[]);
    state.host = "127.0.0.1".to_owned();
    state.port = port;
    dx_test_scratch::write_file(
        scratch.path(),
        &format!("dx/remote-cache/127.0.0.1-{port}.reachable"),
        "no\n",
    );
    assert!(!state.reachable(Some(scratch.path())), "remembered");
    dx_test_scratch::settle_tree(scratch.path()).unwrap();
    assert!(state.reachable(Some(scratch.path())), "asked again");
}
