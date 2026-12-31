use crate::bazelrc::bazelrc;
use crate::capture::capture;
use crate::collect::STAMP;
use crate::command::{HOST_SYSTEM_DIRS, NO_PATH};
use crate::config::Config;
use crate::layout::{OUTPUT_ROOTS, REPOSITORY_CACHE, USER_ROOT, reset};
use crate::processes::{alive, kill_servers_in_workspaces, servers_in_workspaces};
use crate::registry_hashes::STORE;
use crate::server::Server;
#[cfg(target_os = "linux")]
use crate::testkit::outlives_its_main_thread;
use crate::testkit::{bazel_wrapper_runfile, config, probe, recorder, stand_in, stop};
use core::time::Duration;
use dx_path::host::Os;
use std::env;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

#[test]
fn the_server_lives_in_its_root_and_commands_go_through_the_wrapper() {
    let dir = dx_test_scratch::tempdir("nested-root-");
    let (bazel, log) = recorder(dir.path());
    let base = dir.path().join("base");
    let mut first = Server::acquire(config(&base, &bazel)).expect("server");
    assert_eq!(first.home(), base);
    assert_eq!(first.user_root(), base.join("u"));
    assert!(base.join("home").is_dir());
    assert_eq!(
        fs::read_to_string(first.home().join("bazelrc")).expect("bazelrc"),
        bazelrc(&first.config, &first.repository_cache())
    );

    let root = first.enter().expect("enter");
    fs::write(root.join("MODULE.bazel"), "").expect("write");
    let run = capture(first.bazel_command(&root, &["info", "release"]), "bazel");
    assert!(run.status.success(), "{}", run.combined());
    let calls = fs::read_to_string(&log).expect("log");
    let user_root = first.user_root();
    assert_eq!(
        calls,
        format!(
            "{}|unset|--output_user_root={} --max_idle_secs=60 --host_jvm_args=-Xmx1g --host_jvm_args=-XX:+PrintClassHistogram --bazelrc={} --nohome_rc --nosystem_rc info release\n",
            root.canonicalize().expect("canonical root").display(),
            user_root.display(),
            first.home().join("bazelrc").display()
        )
    );
    let again = first.enter().expect("enter again");
    assert_eq!(again, root);
    assert_eq!(fs::read_dir(&root).expect("list").count(), 0);
}

#[test]
fn the_shim_runs_the_pinned_bazel_with_the_startup_options() {
    let shim = bazel_wrapper_runfile();
    let dir = dx_test_scratch::tempdir("nested-shim-");
    let (bazel, log) = recorder(dir.path());
    let shimmed = Config {
        shim: Some(shim.clone()),
        ..config(&dir.path().join("base"), &bazel)
    };
    let mut server = Server::acquire(shimmed).expect("slot");
    assert_eq!(
        fs::read(server.wrapper()).expect("installed"),
        fs::read(&shim).expect("shim")
    );
    let root = server.enter().expect("enter");
    let run = capture(server.bazel_command(&root, &["info", "release"]), "bazel");
    assert!(run.status.success(), "{}", run.combined());
    assert_eq!(
        fs::read_to_string(&log).expect("log"),
        format!(
            "{}|unset|--output_user_root={} --max_idle_secs=60 --host_jvm_args=-Xmx1g --host_jvm_args=-XX:+PrintClassHistogram --bazelrc={} --nohome_rc --nosystem_rc info release\n",
            root.canonicalize().expect("canonical root").display(),
            server.user_root().display(),
            server.home().join("bazelrc").display()
        )
    );
}

#[test]
fn an_unusable_shared_root_falls_back_to_private_caches() {
    let dir = dx_test_scratch::tempdir("nested-unusable-");
    let (bazel, _) = recorder(dir.path());
    let file = dir.path().join("file");
    fs::write(&file, "").expect("write");
    let server = Server::acquire(Config {
        shared: Some(file.join("root")),
        ..config(&dir.path().join("base"), &bazel)
    })
    .expect("server");
    assert_eq!(
        server.repository_cache(),
        server.home().join(REPOSITORY_CACHE)
    );
    let rc = fs::read_to_string(server.home().join("bazelrc")).expect("bazelrc");
    assert!(rc.contains("common --disk_cache=\n"), "{rc}");
    assert_eq!(server.user_root(), server.home().join(USER_ROOT));
}

#[test]
fn a_shared_root_holds_the_output_user_root_until_the_server_drops() {
    let dir = dx_test_scratch::tempdir("nested-output-");
    let (bazel, _) = recorder(dir.path());
    let shared = dir.path().join("shared");
    let server = Server::acquire(Config {
        shared: Some(shared.clone()),
        ..config(&dir.path().join("base"), &bazel)
    })
    .expect("server");
    let user_root = server.user_root();
    if matches!(Os::host(), Os::Windows) {
        assert_eq!(user_root, server.home().join(USER_ROOT));
        return;
    }
    assert_eq!(
        user_root.parent(),
        Some(shared.join(OUTPUT_ROOTS).as_path())
    );
    let args = fs::read_to_string(server.wrapper().with_extension("args")).expect("args");
    assert!(
        args.contains(&format!("--output_user_root={}\n", user_root.display())),
        "{args}"
    );
    fs::create_dir_all(user_root.join("base/external")).expect("mkdir");
    drop(server);
    assert!(!user_root.exists());
}

#[test]
fn a_dropped_server_leaves_the_shared_caches_within_the_limit() {
    let dir = dx_test_scratch::tempdir("nested-limit-");
    let (bazel, _) = recorder(dir.path());
    let shared = dir.path().join("shared");
    let server = Server::acquire(Config {
        limit: 800,
        shared: Some(shared.clone()),
        ..config(&dir.path().join("base"), &bazel)
    })
    .expect("server");
    let downloads = server.repository_cache().join("content_addressable/sha256");
    let cached = ["a", "b"].map(|digest| downloads.join(digest).join("file"));
    for file in cached.iter().chain([&shared.join(STAMP)]) {
        fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
        fs::write(file, [0u8; 100]).expect("write");
        dx_test_scratch::set_modified(file, SystemTime::UNIX_EPOCH + Duration::from_hours(1))
            .expect("mtime");
    }
    drop(server);
    assert_eq!(cached.iter().filter(|file| file.exists()).count(), 1);
}

#[test]
fn a_lock_left_in_the_workspace_is_learned_on_enter_and_on_drop() {
    let dir = dx_test_scratch::tempdir("nested-learn-");
    let (bazel, _) = recorder(dir.path());
    let shared = dir.path().join("shared");
    let mut server = Server::acquire(Config {
        shared: Some(shared.clone()),
        ..config(&dir.path().join("base"), &bazel)
    })
    .expect("server");
    let stored = || fs::read_to_string(shared.join(STORE)).unwrap_or_default();
    let root = server.enter().expect("enter");
    assert_eq!(stored(), "");
    let lock = root.join("MODULE.bazel.lock");
    let hashes = |module: &str| {
        let hash = "a".repeat(64);
        format!(r#"{{"registryFileHashes": {{"https://bcr.bazel.build/{module}": "{hash}"}}}}"#)
    };
    fs::write(&lock, hashes("entered")).expect("write");
    assert_eq!(server.enter().expect("enter again"), root);
    assert!(!lock.exists());
    assert!(stored().contains("entered"), "{}", stored());
    fs::write(&lock, hashes("dropped")).expect("write");
    drop(server);
    assert!(stored().contains("entered"), "{}", stored());
    assert!(stored().contains("dropped"), "{}", stored());
}

#[test]
fn without_a_shared_root_no_hashes_are_stored() {
    let dir = dx_test_scratch::tempdir("nested-unlearned-");
    let (bazel, _) = recorder(dir.path());
    let base = dir.path().join("base");
    let mut server = Server::acquire(config(&base, &bazel)).expect("server");
    let lock = server.enter().expect("enter").join("MODULE.bazel.lock");
    let hash = "a".repeat(64);
    let hashes = format!(r#"{{"registryFileHashes": {{"https://bcr.bazel.build/a": "{hash}"}}}}"#);
    fs::write(&lock, &hashes).expect("write");
    let _root = server.enter().expect("enter again");
    fs::write(&lock, hashes).expect("write");
    drop(server);
    for place in [dir.path(), &base] {
        assert!(!place.join(STORE).exists());
    }
}

#[test]
fn commands_strip_the_test_environment_and_put_the_wrapper_first() {
    let dir = dx_test_scratch::tempdir("nested-env-");
    let (bazel, _) = recorder(dir.path());
    let server = Server::acquire(config(&dir.path().join("base"), &bazel)).expect("slot");
    let env_probe = probe();
    let env = env_probe.as_path();
    let command = server
        .command(env, &[("PATH", "/custom"), ("KEEP", "1")])
        .expect("command");
    let run = capture(command, "env");
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(lines.contains(&"KEEP=1"), "{}", run.stdout);
    let wrapper_dir = server.home().join("bin");
    let want = search_path(&[&wrapper_dir, Path::new("/custom")]);
    assert!(lines.contains(&want.as_str()), "{}", run.stdout);
    assert!(
        !lines.iter().any(|line| line.starts_with("TEST_")),
        "{}",
        run.stdout
    );
}

#[test]
fn commands_get_no_host_path_and_a_home_in_the_root() {
    let dir = dx_test_scratch::tempdir("nested-nopath-");
    let (bazel, _) = recorder(dir.path());
    let server = Server::acquire(config(&dir.path().join("base"), &bazel)).expect("server");
    let command = server.command(&probe(), &[]).expect("command");
    let run = capture(command, "env");
    let lines: Vec<&str> = run.stdout.lines().collect();
    let want_path = search_path(&[&server.home().join("bin"), Path::new(NO_PATH)]);
    let want_home = format!("HOME={}", server.home().join("home").display());
    assert!(lines.contains(&want_path.as_str()), "{}", run.stdout);
    assert!(lines.contains(&want_home.as_str()), "{}", run.stdout);
}

#[test]
fn front_directories_go_ahead_of_the_wrapper_on_path() {
    let dir = dx_test_scratch::tempdir("nested-front-");
    let (bazel, _) = recorder(dir.path());
    let server = Server::acquire(config(&dir.path().join("base"), &bazel)).expect("slot");
    let front = dir.path().join("front");
    let command = server
        .command_with_front(&probe(), &[("PATH", "/custom")], &[&front])
        .expect("command");
    let run = capture(command, "env");
    let wrapper_dir = server.home().join("bin");
    let want = search_path(&[&front, &wrapper_dir, Path::new("/custom")]);
    assert!(
        run.stdout.lines().any(|line| line == want),
        "{}",
        run.stdout
    );
}

fn search_path(dirs: &[&Path]) -> String {
    let system = HOST_SYSTEM_DIRS.iter().map(Path::new);
    let joined = env::join_paths(dirs.iter().copied().chain(system)).expect("join");
    format!("PATH={}", joined.to_string_lossy())
}

#[test]
fn servers_with_a_foreign_output_root_are_found_and_stopped_by_workspace() {
    let dir = dx_test_scratch::tempdir("nested-stray-");
    let workspaces = dir.path().join("w");
    let outside_root = dir.path().join("1/w");
    let mut stray = stand_in(&workspaces.join("consumer"));
    let other = stand_in(&outside_root.join("consumer"));
    let (stray_pid, other_pid) = (stray.id(), other.id());
    assert_eq!(servers_in_workspaces(&workspaces), vec![stray_pid]);
    assert_eq!(servers_in_workspaces(&outside_root), vec![other_pid]);
    assert_eq!(kill_servers_in_workspaces(&workspaces), Vec::<u32>::new());
    drop(stray.wait());
    assert!(!alive(stray_pid));
    assert!(alive(other_pid));
    stop(other, &outside_root);
}

#[test]
fn shutdown_stops_a_server_outside_the_pinned_output_root() {
    let dir = dx_test_scratch::tempdir("nested-shutdown-");
    let mut server = Server::acquire(config(dir.path(), &probe())).expect("acquire");
    let mut stray = stand_in(&server.home().join("w/consumer"));
    let pid = stray.id();
    assert_eq!(server.servers(), vec![pid]);
    assert_eq!(server.shutdown(), Vec::<u32>::new());
    drop(stray.wait());
    assert!(!alive(pid));
}

#[test]
fn entering_stops_only_the_servers_below_the_workspace() {
    let dir = dx_test_scratch::tempdir("nested-enter-");
    let mut server = Server::acquire(config(dir.path(), &probe())).expect("acquire");
    let root = server.enter().expect("enter");
    let kept = stand_in(&root);
    let mut below = stand_in(&root.join("member"));
    let below_pid = below.id();
    fs::create_dir_all(root.join("member")).expect("mkdir");
    assert_eq!(server.enter().expect("enter again"), root);
    drop(below.wait());
    assert!(!alive(below_pid));
    assert!(alive(kept.id()));
    assert!(!root.join("member").exists());
    stop(kept, &root);
}

#[cfg(target_os = "linux")]
#[test]
fn shutdown_returns_only_after_every_thread_of_the_server_exits() {
    let dir = dx_test_scratch::tempdir("nested-linger-");
    let (bazel, log) = recorder(dir.path());
    let mut server = Server::acquire(config(&dir.path().join("base"), &bazel)).expect("acquire");
    let root = server.enter().expect("enter");
    let mut lingering = outlives_its_main_thread(&root);
    let pid = lingering.id();
    assert_eq!(server.servers(), vec![pid]);
    assert_eq!(server.shutdown(), Vec::<u32>::new());
    dx_test_wait::pid_gone(pid, Duration::ZERO).expect("the server exited");
    drop(lingering.wait());
    let calls = fs::read_to_string(&log).expect("log");
    assert!(calls.trim_end().ends_with(" shutdown"), "{calls}");
}

#[test]
fn drop_stops_a_server_outside_the_pinned_output_root() {
    let dir = dx_test_scratch::tempdir("nested-drop-");
    let server = Server::acquire(config(dir.path(), &probe())).expect("acquire");
    let mut stray = stand_in(&server.home().join("w/consumer"));
    let pid = stray.id();
    assert_eq!(server.servers(), vec![pid]);
    drop(server);
    drop(stray.wait());
    assert!(!alive(pid));
}

#[test]
fn claiming_a_slot_stops_a_server_left_outside_the_pinned_output_root() {
    let dir = dx_test_scratch::tempdir("nested-claim-");
    let workspace = dir.path().join("w/consumer");
    fs::create_dir_all(&workspace).expect("mkdir");
    let mut stray = stand_in(&workspace);
    let pid = stray.id();
    assert_eq!(servers_in_workspaces(&dir.path().join("w")), vec![pid]);
    let server = Server::acquire(config(dir.path(), &probe())).expect("acquire");
    drop(stray.wait());
    assert!(!alive(pid));
    drop(server);
}

#[test]
fn reset_empties_the_workspace_and_removes_links_without_following_them() {
    use std::os::unix::fs::symlink as unix_symlink;
    let dir = dx_test_scratch::tempdir("nested-reset-");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).expect("mkdir");
    fs::write(outside.join("keep"), "").expect("write");
    let root = dir.path().join("ws");
    fs::create_dir_all(root.join("pkg/locked")).expect("mkdir");
    fs::write(root.join("MODULE.bazel"), "").expect("write");
    unix_symlink(&outside, root.join("bazel-out")).expect("link");
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(root.join("pkg/locked"), fs::Permissions::from_mode(0o500))
            .expect("chmod");
    }
    dx_test_scratch::obey_permissions();
    reset(&root).expect("reset");
    assert_eq!(fs::read_dir(&root).expect("list").count(), 0);
    assert!(outside.join("keep").exists());
}
