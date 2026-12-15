use crate::isolation::Isolation;
use crate::manifest::{HostPaths, Net};
#[cfg(target_os = "linux")]
use crate::probes::{real_ids, status_id};
use dx_path::host::Os;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const IDS: (u32, u32) = (1001, 118);

struct FakeHost {
    dir: dx_test_scratch::TempDir,
    host: HostPaths,
}

#[test]
fn isolation_script_masks_before_dropping_to_the_real_user() {
    let isolation = Isolation {
        shim: PathBuf::from("/q/bin/ambient-tool"),
        tools: vec![PathBuf::from("/usr/bin/x86_64-linux-gnu-gcc-13")],
        sdk_dirs: vec![PathBuf::from("/opt")],
        home_dirs: vec![PathBuf::from("/home/u/.cargo")],
        home_files: vec![PathBuf::from("/home/u/my rc")],
        ip: PathBuf::from("/usr/sbin/ip"),
        uid: 1001,
        gid: 118,
        launcher: PathBuf::new(),
        grants: Vec::new(),
        denies: Vec::new(),
        group: None,
    };
    assert_eq!(
        isolation.script(Net::Denied),
        "set -eu\n'/usr/sbin/ip' link set lo up\nmount -t tmpfs dx-hermetic '/opt'\nmount -t tmpfs dx-hermetic '/home/u/.cargo'\nmount --bind /dev/null '/home/u/my rc'\nmount --bind '/q/bin/ambient-tool' '/usr/bin/x86_64-linux-gnu-gcc-13'\nexec unshare --user --map-user=1001 --map-group=118 -- \"$@\"\n"
    );
    assert!(!isolation.script(Net::Allowed).contains("link set lo up"));
    let command = isolation.command(Os::Linux, Net::Denied, &["/bin/true".to_owned()]);
    assert_eq!(command.get_program(), "/usr/bin/unshare");
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        &args[..5],
        ["--user", "--map-root-user", "--mount", "--net", "--"]
    );
    assert_eq!(args.last().map(String::as_str), Some("/bin/true"));
    let fetch = isolation.command(Os::Linux, Net::Allowed, &[]);
    assert!(!fetch.get_args().any(|arg| arg == "--net"));
}

#[test]
fn isolation_command_dispatches_on_the_os() {
    let isolation = Isolation {
        launcher: PathBuf::from("appcontainer_run.exe"),
        ..Isolation::default()
    };
    let inner = ["/bin/true".to_owned()];
    assert_eq!(
        isolation
            .command(Os::Linux, Net::Denied, &inner)
            .get_program(),
        "/usr/bin/unshare"
    );
    assert_eq!(
        isolation
            .command(Os::Macos, Net::Denied, &inner)
            .get_program(),
        "/usr/bin/sandbox-exec"
    );
    assert_eq!(
        isolation
            .command(Os::Windows, Net::Denied, &inner)
            .get_program(),
        "appcontainer_run.exe"
    );
}

fn fake_host() -> FakeHost {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let root = dir.path();
    for sub in ["sbin", "bin", "sdk", "sdk/bin", "kept-sdk"] {
        fs::create_dir_all(root.join(sub)).unwrap();
    }
    for file in ["sbin/ip", "bin/cc", "bin/gcc-13", "bin/git", "sdk/bin/node"] {
        dx_testing::write(&root.join(file), "#!/bin/sh\n");
    }
    let host = HostPaths {
        ip_candidates: vec![root.join("missing/ip"), root.join("sbin/ip")],
        sdk_candidates: vec![
            root.join("sdk"),
            root.join("absent-sdk"),
            root.join("kept-sdk"),
        ],
        tool_dirs: vec![root.join("bin"), root.join("sdk/bin")],
    };
    FakeHost { dir, host }
}

#[cfg(target_os = "linux")]
#[test]
fn plan_with_masks_fake_tools_sdks_and_home_config_but_keeps_needed_paths() {
    let fake = fake_host();
    let root = fake.dir.path();
    let home = root.join("home");
    fs::create_dir_all(home.join(".cargo")).unwrap();
    fs::create_dir_all(home.join(".config")).unwrap();
    fs::write(home.join(".netrc"), "machine x\n").unwrap();
    fs::write(home.join(".npmrc"), "x\n").unwrap();
    let shim = root.join("shim");
    let keep = vec![
        home.join(".config/dx"),
        home.join(".npmrc"),
        root.join("kept-sdk"),
        root.join("bin/git"),
    ];
    let isolation = Isolation::plan_with(
        Os::Linux,
        &fake.host,
        real_ids(Os::Linux).unwrap(),
        &shim,
        &keep,
        Some(&home),
    )
    .unwrap();
    assert_eq!(isolation.shim, shim);
    assert_eq!(isolation.home_dirs, vec![home.join(".cargo")]);
    assert_eq!(isolation.home_files, vec![home.join(".netrc")]);
    let status = fs::read_to_string("/proc/self/status").unwrap();
    assert_eq!(Some(isolation.uid), status_id(&status, "Uid:"));
    assert_eq!(Some(isolation.gid), status_id(&status, "Gid:"));
    assert_eq!(isolation.ip, root.join("sbin/ip"));
    assert_eq!(isolation.sdk_dirs, vec![root.join("sdk")]);
    let real = fs::canonicalize(root.join("bin")).unwrap();
    assert_eq!(isolation.tools, vec![real.join("cc"), real.join("gcc-13")]);
}

fn planned_with_home(fake: &FakeHost) -> (Isolation, PathBuf) {
    let root = fake.dir.path();
    let home = root.join("home");
    fs::create_dir_all(home.join(".cargo")).unwrap();
    fs::write(home.join(".netrc"), "machine x\n").unwrap();
    let isolation = Isolation::plan_with(
        Os::Linux,
        &fake.host,
        IDS,
        &root.join("shim"),
        &[],
        Some(&home),
    )
    .unwrap();
    (isolation, home)
}

#[test]
fn windows_denies_drop_grants_their_parents_and_repeats() {
    let fake = fake_host();
    let root = fake.dir.path();
    let (mut isolation, home) = planned_with_home(&fake);
    let planned_tools = isolation.tools.clone();
    isolation.grants = vec![root.join("sdk/bin")];
    isolation.tools.push(root.join("sdk/bin/node"));
    isolation.home_files.push(home.join(".cargo/config.toml"));
    isolation.home_files.push(home.join(".netrc"));
    let denies = isolation.windows_denies();
    let mut expected = vec![
        root.join("kept-sdk"),
        home.join(".cargo"),
        home.join(".netrc"),
    ];
    expected.extend(planned_tools);
    assert_eq!(denies, expected);
    for deny in &denies {
        for grant in &isolation.grants {
            assert!(
                !grant.starts_with(deny) && !deny.starts_with(grant),
                "{deny:?}"
            );
        }
    }
}

#[test]
fn windows_denies_are_empty_when_the_grants_cover_everything() {
    let fake = fake_host();
    let (mut isolation, _) = planned_with_home(&fake);
    assert_ne!(isolation.windows_denies(), Vec::<PathBuf>::new());
    isolation.grants = vec![fake.dir.path().to_path_buf()];
    isolation.grants.extend(isolation.tools.clone());
    assert_eq!(isolation.windows_denies(), Vec::<PathBuf>::new());
}

#[cfg(target_os = "linux")]
#[test]
fn plan_with_fails_without_ip() {
    let mut fake = fake_host();
    fake.host.ip_candidates = vec![fake.dir.path().join("none/ip")];
    let err = Isolation::plan_with(
        Os::Linux,
        &fake.host,
        IDS,
        &fake.dir.path().join("shim"),
        &[],
        None,
    )
    .unwrap_err();
    assert_eq!(
        err,
        "namespace isolation needs ip from iproute2 to raise loopback"
    );
}

#[test]
fn plan_with_keep_covering_every_sdk_masks_none() {
    let fake = fake_host();
    let keep = fake.host.sdk_candidates.clone();
    let isolation = Isolation::plan_with(
        Os::Linux,
        &fake.host,
        IDS,
        &fake.dir.path().join("shim"),
        &keep,
        None,
    )
    .unwrap();
    assert_eq!(isolation.sdk_dirs, Vec::<PathBuf>::new());
    assert!(isolation.home_dirs.is_empty() && isolation.home_files.is_empty());
}

#[test]
fn macos_profile_denies_network_except_loopback() {
    let isolation = Isolation::default();
    assert_eq!(
        isolation.macos_profile(Net::Allowed),
        "(version 1)(allow default)"
    );
    let denied = isolation.macos_profile(Net::Denied);
    assert!(denied.contains("(deny network*)"));
    assert!(denied.contains("localhost:*"));
    let command = isolation.macos_command(Net::Denied, &["/bin/true".to_owned()]);
    assert_eq!(command.get_program(), "/usr/bin/sandbox-exec");
    let args: Vec<_> = command
        .get_args()
        .map(|item| item.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args[0], "-p");
    assert_eq!(args[2..], ["--", "/bin/true"]);
}

#[test]
fn macos_profile_hides_planned_paths_even_with_network_allowed() {
    let isolation = Isolation {
        tools: vec![PathBuf::from("/nonexistent/bin/cc")],
        sdk_dirs: vec![PathBuf::from("/nonexistent/sdk")],
        home_dirs: vec![PathBuf::from("/nonexistent/ho\"me")],
        home_files: vec![PathBuf::from("/nonexistent/.netrc")],
        ..Isolation::default()
    };
    let profile = isolation.macos_profile(Net::Allowed);
    assert!(!profile.contains("deny network"));
    assert!(profile.contains("(deny file-read* (subpath \"/nonexistent/sdk\"))"));
    assert!(profile.contains("(deny file-read* (subpath \"/nonexistent/ho\\\"me\"))"));
    assert!(profile.contains("(deny file-read* (literal \"/nonexistent/.netrc\"))"));
    assert!(profile.contains("(deny process-exec (literal \"/nonexistent/bin/cc\"))"));
}

#[test]
fn windows_command_runs_the_launcher_with_grants_and_network_flag() {
    let isolation = Isolation {
        launcher: PathBuf::from("appcontainer_run.exe"),
        grants: vec![PathBuf::from("C:\\q\\work"), PathBuf::from("C:\\tools")],
        denies: vec![PathBuf::from("C:\\q\\secret")],
        ..Isolation::default()
    };
    let inner = ["cmd.exe".to_owned(), "/c".to_owned()];
    let args = |net| -> Vec<String> {
        let command = isolation.windows_command(net, &inner);
        assert_eq!(command.get_program(), "appcontainer_run.exe");
        command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    };
    let pairs = |values: &[String], flag: &str| -> Vec<String> {
        values
            .windows(2)
            .filter(|pair| pair[0] == flag)
            .map(|pair| pair[1].clone())
            .collect()
    };
    let denied = args(Net::Denied);
    let name = &pairs(&denied, "--name")[0];
    assert!(name.starts_with("dx-hermetic-"), "{denied:?}");
    assert_eq!(pairs(&denied, "--grant"), ["C:\\q\\work", "C:\\tools"]);
    assert_eq!(pairs(&denied, "--deny"), ["C:\\q\\secret"]);
    assert!(!denied.iter().any(|arg| arg == "--net"), "{denied:?}");
    let split = denied.iter().position(|arg| arg == "--").unwrap();
    assert_eq!(denied[split + 1..], ["cmd.exe", "/c"]);
    let allowed = args(Net::Allowed);
    assert!(allowed.iter().any(|arg| arg == "--net"), "{allowed:?}");
    assert_ne!(pairs(&allowed, "--name")[0], *name);
}

#[test]
fn windows_runs_in_a_group_leave_the_acls_to_the_groups() {
    let isolation = Isolation {
        launcher: PathBuf::from("appcontainer_run.exe"),
        grants: vec![
            PathBuf::from(r"\\?\C:\q\work"),
            PathBuf::from(r"\\?\UNC\h\s\work"),
        ],
        denies: vec![
            PathBuf::from("C:\\q\\secret"),
            PathBuf::from(r"\\?\UNC\h\s\secret"),
        ],
        group: Some("dxh-7".to_owned()),
        ..Isolation::default()
    };
    let args = |command: Command| -> Vec<String> {
        command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    };
    let run = args(isolation.windows_command(Net::Denied, &["cmd.exe".to_owned()]));
    assert_eq!(
        run[2..],
        ["--backend", "user", "--group", "dxh-7", "--", "cmd.exe"]
    );
    let setup = args(isolation.windows_group_command("--setup-group", "dxh-7"));
    assert_eq!(
        setup,
        [
            "--backend",
            "user",
            "--setup-group",
            "dxh-7",
            "--grant",
            "C:\\q\\work",
            "--grant",
            r"\\h\s\work"
        ]
    );
    let host = args(isolation.windows_host_command("--ensure-host-denies"));
    assert_eq!(
        host,
        [
            "--backend",
            "user",
            "--ensure-host-denies",
            "--deny",
            "C:\\q\\secret",
            "--deny",
            r"\\h\s\secret"
        ]
    );
}

#[test]
fn plan_with_needs_ip_only_on_linux() {
    let mut fake = fake_host();
    fake.host.ip_candidates = vec![fake.dir.path().join("none/ip")];
    let shim = fake.dir.path().join("shim");
    assert_eq!(
        Isolation::plan_with(Os::Linux, &fake.host, IDS, &shim, &[], None).unwrap_err(),
        "namespace isolation needs ip from iproute2 to raise loopback"
    );
    for os in [Os::Macos, Os::Windows] {
        let isolation = Isolation::plan_with(os, &fake.host, IDS, &shim, &[], None).unwrap();
        assert_eq!(isolation.ip, PathBuf::new(), "{os:?}");
    }
}

#[test]
fn plan_with_computes_denies_only_on_windows() {
    let fake = fake_host();
    let shim = fake.dir.path().join("shim");
    let linux = Isolation::plan_with(Os::Linux, &fake.host, IDS, &shim, &[], None).unwrap();
    let macos = Isolation::plan_with(Os::Macos, &fake.host, IDS, &shim, &[], None).unwrap();
    let windows = Isolation::plan_with(Os::Windows, &fake.host, IDS, &shim, &[], None).unwrap();
    assert_eq!(linux.denies, Vec::<PathBuf>::new());
    assert_eq!(macos.denies, Vec::<PathBuf>::new());
    assert_eq!(windows.denies, windows.windows_denies());
}
