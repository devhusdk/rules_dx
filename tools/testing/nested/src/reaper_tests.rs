#[cfg(windows)]
use crate::layout::WORKSPACES;
use crate::processes::{alive, servers_in_workspaces};
#[cfg(unix)]
use crate::testkit::{gone, stand_in};
use crate::testkit::{held, reaper_waiting, spawn_piped_reaper};
#[cfg(windows)]
use core::time::Duration;
use std::fs;

#[cfg(unix)]
#[test]
fn the_reaper_stops_servers_after_the_owner_is_killed() {
    let dir = dx_test_scratch::tempdir("nested-reaper-");
    let home = dir.path().to_path_buf();
    let workspaces = home.join("w");
    fs::create_dir_all(&workspaces).expect("mkdir");
    let mut owner = held(&[]);
    let mut stray = stand_in(&workspaces.join("consumer"));
    let pid = stray.id();
    assert_eq!(servers_in_workspaces(&workspaces), vec![pid]);
    let mut reaper = spawn_piped_reaper(owner.id(), &home);
    let _log = reaper_waiting(&mut reaper);
    assert!(alive(pid));
    owner.kill().expect("kill owner");
    drop(owner.wait());
    gone(pid);
    drop(stray.wait());
    drop(reaper.wait());
}

#[cfg(windows)]
#[test]
fn the_reaper_stops_servers_after_the_owner_is_killed() {
    let scratch = dx_test_scratch::tempdir("dx-tools-testing-nested-");
    let home = scratch.path().to_path_buf();
    let workspaces = home.join(WORKSPACES);
    fs::create_dir_all(&workspaces).expect("mkdir");
    let flag = format!(
        "--workspace_directory={}",
        workspaces.join("consumer").display()
    );
    let mut owner = held(&[]);
    let mut stray = held(&[&flag]);
    let pid = stray.id();
    assert!(servers_in_workspaces(&workspaces).contains(&pid));
    let mut reaper = spawn_piped_reaper(owner.id(), &home);
    let log = reaper_waiting(&mut reaper);
    if let Some(status) = reaper.try_wait().expect("poll the reaper") {
        panic!(
            "the reaper exited before the owner did: {status}\nreaper log:\n{}",
            log.join().unwrap_or_default()
        );
    }
    assert!(alive(pid));
    owner.kill().expect("kill owner");
    drop(owner.wait());
    if let Err(error) = dx_test_wait::pid_gone(pid, Duration::from_secs(30)) {
        let status = reaper.try_wait();
        drop(reaper.kill());
        panic!(
            "the reaper did not stop the stand-in: {error}\nreaper: {status:?}\nreaper log:\n{}\nservers_in_workspaces: {:?}",
            log.join().unwrap_or_default(),
            servers_in_workspaces(&workspaces)
        );
    }
    drop(stray.wait());
    drop(reaper.wait());
}
