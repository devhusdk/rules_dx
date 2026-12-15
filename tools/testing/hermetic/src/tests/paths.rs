use crate::constants::{
    AMBIENT_MARKER, HOME_MARKER, MACOS_DENIED_MARKER, MISS_MARKER, NETWORK_MARKER, SDK_DIRS,
    TOOL_DIRS, WINDOWS_DENIED_MARKER, shim, shim_name,
};
use crate::manifest::HostPaths;
use crate::paths::{
    action_path, ambient_is_masked, ambient_shim_path, applets_dir, canonical, host_bash, markers,
    miss_marker, msvc_denies_apply, network_evidence, real_home, sdk_candidates, shell_flag,
    tool_dirs, windows_bash, windows_host_dirs, windows_msvc_denies, windows_passthrough,
    windows_tool_dirs,
};
use crate::probes::{leaks_build_windows, probe_expectation};
use dx_path::host::Os;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn cache_miss_marker_follows_the_host_os() {
    assert_eq!(miss_marker(Os::Linux), MISS_MARKER);
    assert_eq!(miss_marker(Os::Macos), MACOS_DENIED_MARKER);
    assert_eq!(miss_marker(Os::Windows), MISS_MARKER);
}

#[test]
fn markers_follow_the_host_os() {
    assert_eq!(
        markers(Os::Linux),
        (AMBIENT_MARKER, NETWORK_MARKER, HOME_MARKER)
    );
    assert_eq!(
        markers(Os::Macos),
        (
            "Operation not permitted",
            "Operation not permitted",
            HOME_MARKER
        )
    );
    assert_eq!(
        markers(Os::Windows),
        (AMBIENT_MARKER, WINDOWS_DENIED_MARKER, HOME_MARKER)
    );
    assert_eq!(
        probe_expectation("network", Os::Macos).1,
        "Operation not permitted"
    );
    assert_eq!(probe_expectation("network", Os::Linux).1, NETWORK_MARKER);
}

#[test]
fn windows_tool_dirs_lists_python_node_jdk_and_llvm() {
    let scratch = dx_test_scratch::tempdir("dx-hermetic-win");
    let root = scratch.path().to_path_buf();
    let pf = root.join("pf");
    let local = root.join("local");
    for dir in [
        pf.join("Python312"),
        pf.join("nodejs"),
        pf.join("Java").join("jdk-21").join("bin"),
        pf.join("LLVM").join("bin"),
        pf.join("Eclipse Adoptium").join("jdk-17").join("bin"),
        local.join("Programs").join("Python").join("Python311"),
        pf.join("Other"),
    ] {
        fs::create_dir_all(&dir).unwrap();
    }
    let dirs = windows_tool_dirs(Some(&pf), Some(&local));
    let canon = |path: PathBuf| canonical(&path).unwrap();
    let want = [
        canon(pf.join("Python312")),
        canon(pf.join("Java").join("jdk-21").join("bin")),
        canon(pf.join("Eclipse Adoptium").join("jdk-17").join("bin")),
        canon(pf.join("nodejs")),
        canon(pf.join("LLVM").join("bin")),
        canon(local.join("Programs").join("Python").join("Python311")),
    ];
    assert_eq!(dirs, want);
    assert_eq!(windows_tool_dirs(None, None), Vec::<PathBuf>::new());
}

#[test]
fn canonical_paths_have_no_verbatim_prefix() {
    let scratch = dx_test_scratch::tempdir("dx-hermetic-canonical");
    let dir = scratch.path().to_path_buf();
    let real = canonical(&dir).unwrap();
    assert_eq!(dx_path::without_verbatim(&real), real);
    assert!(canonical(&dir.join("dx-hermetic-missing-path")).is_none());
}

#[test]
fn windows_leak_package_uses_powershell_and_keeps_the_markers() {
    let build = leaks_build_windows("python");
    assert!(build.contains("cmd_ps = \"python --version | Out-File"));
    assert!(build.contains("dx-hermetic: home config absent"));
    assert!(build.contains("TcpClient('1.1.1.1', 443)"));
    assert!(build.contains("os error "));
    assert!(!build.contains("/dev/tcp"));
    assert_eq!(build.matches("\"manual\"").count(), 3);
    assert!(build.contains("\"requires-network\""));
}

#[test]
fn action_path_is_system_only() {
    assert_eq!(
        action_path(
            Os::Windows,
            Some(r"D:\Win"),
            Some(Path::new(r"C:\q\shims")),
            Path::new(""),
        ),
        r"D:\Win\System32;D:\Win;D:\Win\System32\WindowsPowerShell\v1.0;C:\q\shims"
    );
    assert_eq!(
        action_path(Os::Windows, None, None, Path::new("")),
        r"C:\Windows\System32;C:\Windows;C:\Windows\System32\WindowsPowerShell\v1.0"
    );
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(
            action_path(os, Some(r"D:\Win"), None, Path::new("/q/applets")),
            "/q/applets"
        );
    }
}

#[test]
fn shim_and_its_name_follow_the_os() {
    assert!(shim(Os::Windows).starts_with("@echo off\r\n"));
    assert!(shim(Os::Windows).ends_with("exit /b 97\r\n"));
    assert_eq!(shim_name(Os::Windows), "ambient-tool.cmd");
    for os in [Os::Linux, Os::Macos] {
        assert!(shim(os).starts_with("#!/bin/sh\n"));
        assert!(shim(os).ends_with("exit 97\n"));
        assert_eq!(shim_name(os), "ambient-tool");
    }
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        assert!(shim(os).contains(AMBIENT_MARKER), "{os:?}");
    }
}

#[test]
fn network_evidence_follows_the_os() {
    assert_eq!(
        network_evidence(Os::Macos),
        "sandbox-exec profile, loopback only"
    );
    assert_eq!(
        network_evidence(Os::Windows),
        "AppContainer without network capabilities"
    );
    assert_eq!(
        network_evidence(Os::Linux),
        "fresh network namespace with loopback only"
    );
}

#[test]
fn shell_flag_is_only_passed_on_windows() {
    let bash = Path::new(r"C:\msys64\usr\bin\bash.exe");
    assert_eq!(
        shell_flag(Some(bash), Os::Windows).as_deref(),
        Some(r"--shell_executable=C:\msys64\usr\bin\bash.exe")
    );
    assert_eq!(shell_flag(None, Os::Windows), None);
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(shell_flag(Some(bash), os), None);
    }
}

#[test]
fn windows_msvc_denies_lists_the_existing_visual_studio_and_sdk_trees() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let pf = dir.path().join("pf");
    let pf86 = dir.path().join("pf86");
    for path in [
        pf86.join("Microsoft Visual Studio"),
        pf86.join("Windows Kits"),
        pf86.join("Microsoft SDKs"),
        pf.join("Microsoft Visual Studio"),
        pf.join("Other"),
    ] {
        fs::create_dir_all(&path).unwrap();
    }
    assert_eq!(
        windows_msvc_denies(Some(&pf), Some(&pf86)),
        [
            pf86.join("Microsoft Visual Studio"),
            pf.join("Microsoft Visual Studio"),
            pf86.join("Windows Kits"),
            pf86.join("Microsoft SDKs"),
        ]
    );
    assert_eq!(
        windows_msvc_denies(Some(&pf), Some(&pf)),
        [pf.join("Microsoft Visual Studio")]
    );
    assert_eq!(windows_msvc_denies(None, None), Vec::<PathBuf>::new());
}

#[test]
fn windows_passthrough_drops_bazel_vc_when_visual_studio_is_denied() {
    let open = windows_passthrough(false);
    assert!(open.contains(&"BAZEL_VC") && open.contains(&"BAZEL_VC_FULL_VERSION"));
    let denied = windows_passthrough(true);
    assert!(!denied.iter().any(|key| key.starts_with("BAZEL_VC")));
    assert!(denied.contains(&"BAZEL_LLVM") && denied.contains(&"SystemRoot"));
}

#[test]
fn windows_bash_prefers_bazel_sh_then_the_first_existing_candidate() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let file = |name: &str| {
        let path = dir.path().join(name);
        fs::write(&path, "").unwrap();
        path
    };
    let own = file("own-bash.exe");
    let msys = file("msys-bash.exe");
    let git = file("git-bash.exe");
    let missing = dir.path().join("missing-bash.exe");
    let root = dir.path().join("Windows");
    fs::create_dir_all(&root).unwrap();
    let stub = root.join("bash.exe");
    fs::write(&stub, "").unwrap();
    let system_root = root.to_string_lossy().to_uppercase();
    let candidates = [missing.clone(), msys.clone(), git];
    assert_eq!(
        windows_bash(Some(&own), &system_root, &candidates),
        Some(own)
    );
    assert_eq!(
        windows_bash(Some(&stub), &system_root, &candidates),
        Some(msys.clone())
    );
    assert_eq!(windows_bash(None, &system_root, &candidates), Some(msys));
    assert_eq!(windows_bash(Some(&missing), &system_root, &[stub]), None);
}

#[test]
fn tool_dirs_follow_the_os() {
    let unix: Vec<PathBuf> = TOOL_DIRS.iter().map(PathBuf::from).collect();
    assert_eq!(tool_dirs(Os::Linux), unix);
    assert_eq!(tool_dirs(Os::Macos), unix);
    assert_eq!(tool_dirs(Os::Windows), windows_host_dirs());
}

#[test]
fn sdk_candidates_follow_the_os() {
    assert_eq!(sdk_candidates(Os::Windows), windows_host_dirs());
    for os in [Os::Linux, Os::Macos] {
        let dirs = sdk_candidates(os);
        for fixed in SDK_DIRS {
            assert!(dirs.contains(&PathBuf::from(fixed)), "{os:?} {fixed}");
        }
    }
}

#[test]
fn host_paths_detect_uses_the_given_os() {
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        let host = HostPaths::detect(os);
        assert_eq!(host.tool_dirs, tool_dirs(os), "{os:?}");
        assert_eq!(host.sdk_candidates, sdk_candidates(os), "{os:?}");
    }
}

#[test]
fn real_home_follows_the_os() {
    let profile = Some(PathBuf::from("profile"));
    let passwd = Some(PathBuf::from("passwd"));
    let home = Some(PathBuf::from("home"));
    assert_eq!(
        real_home(Os::Windows, profile.clone(), passwd.clone(), home.clone()),
        profile
    );
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(
            real_home(os, profile.clone(), passwd.clone(), home.clone()),
            passwd
        );
        assert_eq!(real_home(os, profile.clone(), None, home.clone()), home);
    }
}

#[test]
fn ambient_is_masked_covers_sdk_dirs_only_on_windows() {
    let tools = vec![PathBuf::from("/t/cc")];
    let sdks = vec![PathBuf::from("/sdk")];
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        assert!(ambient_is_masked(os, &tools, &sdks, Path::new("/t/cc")));
        assert!(!ambient_is_masked(os, &tools, &sdks, Path::new("/o/cc")));
    }
    let inside = Path::new("/sdk/bin/node");
    assert!(ambient_is_masked(Os::Windows, &tools, &sdks, inside));
    assert!(!ambient_is_masked(Os::Linux, &tools, &sdks, inside));
    assert!(!ambient_is_masked(Os::Macos, &tools, &sdks, inside));
}

#[test]
fn ambient_shim_is_written_only_on_windows() {
    let dir = Path::new("/s");
    assert_eq!(
        ambient_shim_path(Os::Windows, dir, "gcc"),
        Some(dir.join("gcc.cmd"))
    );
    assert_eq!(ambient_shim_path(Os::Linux, dir, "gcc"), None);
    assert_eq!(ambient_shim_path(Os::Macos, dir, "gcc"), None);
}

#[test]
fn applets_dir_is_empty_on_windows_and_the_coreutils_parent_elsewhere() {
    let files = || vec![PathBuf::from("a/b/coreutils")];
    let parent = env::current_dir().unwrap().join("a").join("b");
    assert_eq!(applets_dir(Os::Windows, Vec::new), Ok(PathBuf::new()));
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(applets_dir(os, files), Ok(parent.clone()), "{os:?}");
        assert_eq!(
            applets_dir(os, Vec::new),
            Err("DX_COREUTILS is empty".to_owned()),
            "{os:?}"
        );
    }
}

#[test]
fn host_bash_is_resolved_only_on_windows() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-host-bash-");
    let bash = dir.path().join("bash.exe");
    fs::write(&bash, "").unwrap();
    let drive = dir.path().join("drive");
    let drive = drive.to_str().unwrap();
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(
            host_bash(os, Some(&bash), drive, None, r"C:\Windows"),
            Ok(None),
            "{os:?}"
        );
    }
    assert_eq!(
        host_bash(Os::Windows, Some(&bash), drive, None, r"C:\Windows"),
        Ok(Some(bash))
    );
    assert_eq!(
        host_bash(Os::Windows, None, drive, None, r"C:\Windows"),
        Err("no MSYS bash: set BAZEL_SH".to_owned())
    );
}

#[test]
fn msvc_denies_apply_only_to_msvc_windows() {
    assert!(msvc_denies_apply(Os::Windows, true));
    assert!(!msvc_denies_apply(Os::Windows, false));
    assert!(!msvc_denies_apply(Os::Linux, true));
    assert!(!msvc_denies_apply(Os::Macos, true));
}
