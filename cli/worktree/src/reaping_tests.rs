use super::host::{Host as _, Server};
use crate::reap::{Keep, Reaped, idle};
use crate::tests::*;
use std::path::PathBuf;

const ROOT: &str = "/home/u/.cache/bazel/_bazel_u";

fn server(pid: u32, workspace: &str, root: &str) -> Server {
    Server {
        heap_ceiling: None,
        pid,
        rss_bytes: GIB,
        workspace: Some(PathBuf::from(workspace)),
        output_base: Some(PathBuf::from(format!("{root}/{pid:032x}"))),
        output_user_root: Some(PathBuf::from(root)),
        install_base: None,
    }
}

fn host(servers: &[Server]) -> FakeHost {
    let host = FakeHost::new();
    for server in servers {
        host.servers.lock().expect("servers").push(server.clone());
        host.live(server.pid);
    }
    host
}

fn keep(workspaces: &[&str]) -> Keep {
    Keep {
        workspaces: workspaces.iter().map(PathBuf::from).collect(),
        roots: vec![PathBuf::from(ROOT)],
    }
}

#[test]
fn idle_non_holders_stop_while_busy_holders_and_own_servers_stay() {
    let host = host(&[
        server(1, "/w/idle", ROOT),
        server(2, "/w/busy", ROOT),
        server(3, "/w/holder", ROOT),
        server(4, "/w/own", ROOT),
    ]);
    host.script_server(2, Some(false), Some(0), GIB);
    let reaped = idle(&host, &keep(&["/w/holder", "/w/own"]), 100 * GIB, 120);
    assert_eq!(
        reaped,
        Reaped {
            servers: 1,
            bytes: GIB
        }
    );
    assert_eq!(host.stopped(), vec![1]);
    let left: Vec<u32> = host.servers().iter().map(|server| server.pid).collect();
    assert_eq!(left, vec![2, 3, 4]);
}

#[test]
fn least_recently_used_go_first_until_the_target_is_freed() {
    let host = host(&[
        server(1, "/w/a", ROOT),
        server(2, "/w/b", ROOT),
        server(3, "/w/c", ROOT),
    ]);
    host.script_server(1, Some(true), Some(500), 2 * GIB);
    host.script_server(2, Some(true), Some(100), 2 * GIB);
    host.script_server(3, Some(true), Some(300), 2 * GIB);
    let reaped = idle(&host, &keep(&[]), 3 * GIB, 120);
    assert_eq!(host.stopped(), vec![2, 3]);
    assert_eq!(reaped.bytes, 4 * GIB);
}

#[test]
fn recent_unknown_foreign_and_baseless_servers_stay() {
    let mut baseless = server(4, "/w/d", ROOT);
    baseless.output_base = None;
    let host = host(&[
        server(1, "/w/a", ROOT),
        server(2, "/w/b", ROOT),
        server(3, "/w/c", "/nested/root"),
        baseless,
        server(5, "/w/e", ROOT),
    ]);
    let now = host.now();
    host.script_server(1, Some(true), Some(now - 60), GIB);
    host.script_server(2, None, Some(0), GIB);
    host.script_server(5, Some(true), None, GIB);
    let reaped = idle(&host, &keep(&[]), 100 * GIB, 120);
    assert_eq!(reaped, Reaped::default());
    assert_eq!(host.stopped(), Vec::<u32>::new());
}

#[test]
fn a_stubborn_server_is_not_counted() {
    let host = host(&[server(1, "/w/a", ROOT), server(2, "/w/b", ROOT)]);
    host.stubborn(1);
    let reaped = idle(&host, &keep(&[]), 100 * GIB, 120);
    assert_eq!(host.stopped(), vec![1, 2]);
    assert_eq!(
        reaped,
        Reaped {
            servers: 1,
            bytes: GIB
        }
    );
}

#[test]
fn an_interrupt_stops_the_reap() {
    let host = host(&[server(1, "/w/a", ROOT)]);
    host.stop_after(0, 15);
    assert_eq!(idle(&host, &keep(&[]), 100 * GIB, 120), Reaped::default());
    assert_eq!(host.stopped(), Vec::<u32>::new());
}

#[test]
fn a_server_between_commands_stays_until_it_has_idled_the_full_threshold() {
    let host = host(&[
        server(1, "/w/a", ROOT),
        server(2, "/w/b", ROOT),
        server(3, "/w/c", ROOT),
    ]);
    let now = host.now();
    host.script_server(1, Some(true), Some(now - 839), GIB);
    host.script_server(2, Some(true), Some(now - 840), GIB);
    host.script_server(3, Some(true), Some(now - 900), GIB);
    let reaped = idle(&host, &keep(&[]), 100 * GIB, 840);
    assert_eq!(reaped.servers, 2);
    assert_eq!(host.stopped(), vec![3, 2]);
}
