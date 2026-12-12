use super::servers::{
    heap_ceiling, server_from, shutdown_argv, shutdown_spec, windows_args, windows_flag_value,
};
use super::{Heap, SHUTDOWN_TIMEOUT, Server, hold, nested};
use dx_path::host::Os;
use dx_process_core::lifecycle::Descendants;
use std::path::{Path, PathBuf};

#[test]
fn server_from_reads_a_windows_command_line() {
    let line =
        r"C:\jdk\bin\java.exe -jar C:\i\A-server.jar --output_base=C:\x --workspace_directory=C:\w";
    let server = server_from(9, 5, line, Os::Windows).expect("server");
    assert_eq!(server.pid, 9);
    assert_eq!(server.rss_bytes, 5);
    assert_eq!(server.workspace, Some(PathBuf::from(r"C:\w")));
    assert_eq!(server.output_base, Some(PathBuf::from(r"C:\x")));
    assert_eq!(server_from(9, 5, r"C:\other.exe", Os::Windows), None);
}

#[test]
fn the_last_heap_flag_before_the_jar_is_the_ceiling() {
    let ceiling = |line: &str| {
        server_from(1, 0, line, Os::host())
            .expect("server")
            .heap_ceiling
    };
    for (line, want) in [
        (
            "bazel(a) -Xmx2g -Xms1g -Xmx512m -jar /i/A-server.jar -Xmx9g",
            Some(Heap::Bytes(512 << 20i32)),
        ),
        (
            "bazel(a) -XX:MaxRAMPercentage=50 -Xmx8G -XX:MaxRAMPercentage=25 -jar /i/A-server.jar",
            Some(Heap::Bytes(8 << 30i32)),
        ),
        (
            "bazel(a) -XX:MaxRAMPercentage=62.5 -Xmxjunk -jar /i/A-server.jar",
            Some(Heap::RamPercent(62)),
        ),
        (
            "bazel(a) -Xmx1t -Xmx4096 -Xmx64k -jar /i/A-server.jar",
            Some(Heap::Bytes(64 << 10i32)),
        ),
        (
            "bazel(a) -Xmx -XX:MaxRAMPercentage=101 -jar /i/A-server.jar",
            None,
        ),
        ("bazel(a) -jar /i/A-server.jar --host_jvm_args=-Xmx2g", None),
    ] {
        assert_eq!(ceiling(line), want, "{line}");
    }
}

#[test]
fn a_windows_command_line_names_its_heap_ceiling() {
    let line = r#"C:\jdk\bin\java.exe "-Xmx3g" -XX:MaxRAMPercentage=40 -jar C:\i\A-server.jar --output_base=C:\x"#;
    assert_eq!(
        heap_ceiling(&windows_args(line)),
        Some(Heap::Bytes(3 << 30i32))
    );
    let server = server_from(
        9,
        5,
        r"C:\jdk\bin\java.exe -Xmx6g -jar C:\i\A-server.jar",
        Os::Windows,
    )
    .expect("server");
    assert_eq!(server.heap_ceiling, Some(Heap::Bytes(6 << 30i32)));
}

#[test]
fn a_busy_server_holds_its_ceiling_and_an_idle_one_its_footprint() {
    const GIB: u64 = 1 << 30i32;
    let mut server = Server::new(1, GIB, None, None, None);
    assert_eq!(hold(&server, 32 * GIB, Some(false), 3 * GIB), 8 * GIB);
    assert_eq!(hold(&server, 32 * GIB, None, 3 * GIB), 8 * GIB);
    assert_eq!(hold(&server, 32 * GIB, Some(true), 3 * GIB), 3 * GIB);
    server.heap_ceiling = Some(Heap::RamPercent(50));
    assert_eq!(hold(&server, 32 * GIB, Some(false), 3 * GIB), 16 * GIB);
    server.heap_ceiling = Some(Heap::Bytes(6 * GIB));
    assert_eq!(hold(&server, 32 * GIB, Some(false), 3 * GIB), 6 * GIB);
    assert_eq!(hold(&server, 32 * GIB, Some(true), 7 * GIB), 7 * GIB);
}

#[test]
fn a_server_rooted_where_the_nested_harness_puts_it_is_nested() {
    let rooted = |root: &str| Server::new(1, 0, None, None, Some(PathBuf::from(root)));
    for root in [
        "/home/u/.cache/bazel/_bazel_u/abc/execroot/_main/_tmp/f00/nested/u",
        "/tmp/t/nested/u",
        r"C:\n1a2b3c\u",
        r"\\?\D:\nABCDEF\u",
    ] {
        assert!(nested(&rooted(root)), "{root}");
    }
    for root in [
        "/home/u/.cache/bazel/_bazel_u",
        "/home/u/.cache/bazel/_bazel_u/abc/execroot/_main/_tmp/f00/root/u",
        "/tmp/t/nested/u/x",
        r"C:\n1a2b3c\v",
        r"C:\n1a2b3\u",
        r"C:\x\n1a2b3c\u",
        r"C:\m1a2b3c\u",
    ] {
        assert!(!nested(&rooted(root)), "{root}");
    }
    assert!(!nested(&Server::new(1, 0, None, None, None)));
}

#[test]
fn windows_command_lines_keep_quoted_paths_with_spaces() {
    let line = r#"C:\jdk\bin\java.exe -jar C:\i\A-server.jar "--output_base=C:\Users\John Smith\base" --workspace_directory="C:\my repo\w" --output_user_root=C:\root"#;
    assert_eq!(
        windows_flag_value(line, "--output_base"),
        Some(PathBuf::from(r"C:\Users\John Smith\base"))
    );
    assert_eq!(
        windows_flag_value(line, "--workspace_directory"),
        Some(PathBuf::from(r"C:\my repo\w"))
    );
    assert_eq!(
        windows_flag_value(line, "--output_user_root"),
        Some(PathBuf::from(r"C:\root"))
    );
    assert_eq!(windows_flag_value(line, "--missing"), None);
}

#[test]
fn windows_args_follow_the_c_runtime_quoting_rules() {
    assert_eq!(
        windows_args(r#""C:\Program Files\java.exe" -a "b c" d\"e "f\\" g\\\"h"#),
        vec![
            r"C:\Program Files\java.exe",
            "-a",
            "b c",
            "d\"e",
            r"f\",
            "g\\\"h",
        ]
    );
}

#[test]
fn server_from_tokenizes_per_os() {
    let line = r#"java "-Xmx3g" -jar /i/A-server.jar --output_base=/x"#;
    let windows = server_from(1, 0, line, Os::Windows).expect("server");
    assert_eq!(windows.heap_ceiling, Some(Heap::Bytes(3 << 30i32)));
    let unix = server_from(1, 0, line, Os::Linux).expect("server");
    assert_eq!(unix.heap_ceiling, None);
}

#[test]
fn the_workspace_shutdown_never_waits_for_a_lock_and_keeps_the_server_detachable() {
    let spec = shutdown_spec(Path::new("/bin/bazel"), &["--nohome_rc"], Path::new("/w"));
    assert_eq!(
        spec.argv,
        [
            "/bin/bazel",
            "--nohome_rc",
            "--noblock_for_lock",
            "shutdown"
        ]
    );
    assert_eq!(spec.timeout, SHUTDOWN_TIMEOUT);
    assert_eq!(spec.cwd, Path::new("/w"));
    assert!(matches!(spec.descendants, Descendants::Detachable));
}

#[test]
fn shutdown_targets_the_servers_own_base_and_never_waits_for_its_lock() {
    let server = Server {
        pid: 7,
        rss_bytes: 0,
        workspace: Some(PathBuf::from("/w")),
        output_base: Some(PathBuf::from("/r/abc")),
        output_user_root: Some(PathBuf::from("/r")),
        heap_ceiling: None,
        install_base: None,
    };
    let argv = shutdown_argv(Path::new("/bin/bazel"), &["--nohome_rc"], &server).expect("argv");
    let texts: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        texts,
        [
            "/bin/bazel",
            "--nohome_rc",
            "--output_user_root=/r",
            "--output_base=/r/abc",
            "--noblock_for_lock",
            "shutdown",
        ]
    );
    let no_base = Server {
        output_base: None,
        ..server.clone()
    };
    assert_eq!(shutdown_argv(Path::new("/bin/bazel"), &[], &no_base), None);
    let no_root = Server {
        output_user_root: None,
        install_base: None,
        ..server
    };
    assert_eq!(shutdown_argv(Path::new("/bin/bazel"), &[], &no_root), None);
}

#[cfg(unix)]
mod unix {
    use crate::host::servers::{list_servers_with, parse_servers};
    use std::path::PathBuf;

    #[test]
    fn servers_are_read_from_ps_lines_with_paths_that_hold_spaces() {
        let text = "  10 2048 /usr/bin/other --workspace_directory=/x\n\
         4242 1024 bazel(app) -Xmx4g -jar /i/A-server.jar --max_idle_secs=300 --output_user_root=/home/u/.cache/bazel/_bazel_u --output_base=/home/u/.cache/bazel/_bazel_u/abc --workspace_directory=/home/u/my repo/slot --default_system_javabase=/jdk\n\
         77 notanumber bazel(app) A-server.jar\n";
        let servers = parse_servers(text);
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].pid, 4242);
        assert_eq!(servers[0].rss_bytes, 1024 * 1024);
        assert_eq!(
            servers[0].workspace,
            Some(PathBuf::from("/home/u/my repo/slot"))
        );
        assert_eq!(
            servers[0].output_base,
            Some(PathBuf::from("/home/u/.cache/bazel/_bazel_u/abc"))
        );
        assert_eq!(
            servers[0].output_user_root,
            Some(PathBuf::from("/home/u/.cache/bazel/_bazel_u"))
        );
    }

    #[test]
    fn a_huge_rss_saturates_instead_of_overflowing() {
        let text =
            "4242 18446744073709551615 bazel(app) -jar /i/A-server.jar --workspace_directory=/x\n";
        let servers = parse_servers(text);
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].rss_bytes, u64::MAX);
    }

    #[test]
    fn a_missing_ps_is_unknown_not_empty() {
        let listed = list_servers_with("dx-no-such-ps");
        assert_eq!(listed, None);
    }
}
