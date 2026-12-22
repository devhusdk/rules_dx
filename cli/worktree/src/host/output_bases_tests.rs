use super::output_bases::{
    find_output_bases, names_a_workspace, output_base_idle, output_base_used, scan_install_bases,
    scan_output_bases,
};
use super::roots::{install_roots, remember_roots};
use super::{Host as _, OutputBase, SYSTEM, Server};
use core::slice;
use core::time::Duration;
use dx_os_sys::fs::link_dir;
use dx_path::host::Os;
use std::fs;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time;

#[test]
fn output_bases_are_found_by_their_workspace_marker() {
    let scratch = dx_test_scratch::tempdir("dx-wt-bases-");
    let root = scratch.path().join("root");
    fs::create_dir_all(root.join("install")).expect("install");
    fs::create_dir_all(root.join("aaa")).expect("base");
    let workspace = scratch.path().join("gone/ws");
    fs::write(
        root.join("aaa").join("DO_NOT_BUILD_HERE"),
        format!("{}\n", workspace.display()),
    )
    .expect("marker");
    fs::write(root.join("aaa").join("lock"), "").expect("lock");
    let bases = scan_output_bases(&[root.clone(), root.clone(), scratch.path().join("none")]);
    assert_eq!(
        bases,
        vec![OutputBase {
            dir: root.join("aaa"),
            workspace,
        }]
    );
}

#[test]
fn the_target_of_a_linked_base_is_listed_only_as_the_link() {
    let scratch = dx_test_scratch::tempdir("dx-wt-linked-");
    let root = scratch.path().join("root");
    let elsewhere = scratch.path().join("elsewhere");
    let workspace = scratch.path().join("gone");
    for name in ["other", "target"] {
        dx_test_scratch::write(&elsewhere, &format!("{name}/lock"), "").expect("lock");
        fs::write(
            elsewhere.join(name).join("DO_NOT_BUILD_HERE"),
            workspace.to_string_lossy().as_bytes(),
        )
        .expect("marker");
    }
    fs::create_dir_all(&root).expect("root");
    link_dir(&elsewhere.join("target"), &root.join("link")).expect("link");
    let found: Vec<PathBuf> = scan_output_bases(&[elsewhere.clone(), root.clone()])
        .into_iter()
        .map(|base| base.dir)
        .collect();
    assert_eq!(found, [elsewhere.join("other"), root.join("link")]);
}

#[test]
fn only_a_base_where_bazel_put_it_or_in_its_workspace_can_go() {
    let scratch = dx_test_scratch::tempdir("dx-wt-placed-");
    let name = if cfg!(windows) {
        "abcdefg2"
    } else {
        "0123456789abcdef0123456789abcdef"
    };
    let workspace = scratch.path().join("workspace");
    let root = scratch.path().join("root");
    let elsewhere = scratch.path().join("elsewhere");
    fs::create_dir_all(root.join("install")).expect("installs");
    link_dir(&elsewhere.join(name), &root.join("link")).expect("link");
    for (dir, reason) in [
        (root.join(name), None),
        (workspace.join("ide"), None),
        (root.join("out"), Some("custom path")),
        (elsewhere.join(name), Some("custom path")),
        (root.join("link"), Some("link")),
    ] {
        fs::create_dir_all(&dir).expect("base");
        let base = OutputBase {
            dir,
            workspace: workspace.clone(),
        };
        assert_eq!(base.kept_because(), reason, "{}", base.dir.display());
    }
}

#[test]
fn bazel_names_its_output_bases_by_platform() {
    for (name, unix, windows) in [
        ("0123456789abcdef0123456789abcdef", true, false),
        ("0123456789ABCDEF0123456789ABCDEF", false, false),
        ("0123456789abcdef0123456789abcde", false, false),
        ("abcdefg2", false, true),
        ("abcdefg1", false, false),
        ("abcdefgh2", false, false),
        ("out", false, false),
    ] {
        assert_eq!(names_a_workspace(name, Os::Linux), unix, "{name}");
        assert_eq!(names_a_workspace(name, Os::Macos), unix, "{name}");
        assert_eq!(names_a_workspace(name, Os::Windows), windows, "{name}");
    }
}

#[test]
fn a_marker_without_lock_or_execroot_is_not_an_output_base() {
    let scratch = dx_test_scratch::tempdir("dx-wt-shape-");
    let root = scratch.path().join("root");
    let workspace = scratch.path().join("gone");
    for name in ["bare", "built"] {
        fs::create_dir_all(root.join(name)).expect("dir");
        fs::write(
            root.join(name).join("DO_NOT_BUILD_HERE"),
            workspace.to_string_lossy().as_bytes(),
        )
        .expect("marker");
    }
    fs::create_dir_all(root.join("built").join("execroot")).expect("execroot");
    let found: Vec<PathBuf> = find_output_bases(slice::from_ref(&root), 2)
        .into_iter()
        .map(|base| base.dir)
        .collect();
    assert_eq!(found, vec![root.join("built")]);
}

#[test]
fn a_marker_without_an_absolute_path_is_not_an_output_base() {
    let scratch = dx_test_scratch::tempdir("dx-wt-marker-");
    let root = scratch.path().join("root");
    for (index, text) in ["", "\n", "generated files\n", "src/app\n"]
        .iter()
        .enumerate()
    {
        let dir = root.join(index.to_string());
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join("DO_NOT_BUILD_HERE"), text).expect("marker");
        fs::write(dir.join("lock"), "").expect("lock");
    }
    assert_eq!(scan_output_bases(&[root]), Vec::<OutputBase>::new());
}

#[test]
fn a_project_a_server_keeps_its_output_base_in_has_no_install_bases() {
    let scratch = dx_test_scratch::tempdir("dx-wt-project-");
    let project = dx_path::without_verbatim(&fs::canonicalize(scratch.path()).expect("canonical"))
        .join("project");
    let old = time::SystemTime::now()
        .checked_sub(Duration::from_hours(2))
        .expect("in range");
    let [bazel, jarless, other] = [
        "0123456789abcdef0123456789abcdef",
        "fedcba9876543210fedcba9876543210",
        "bin",
    ]
    .map(|name| project.join("install").join(name));
    for dir in [&bazel, &jarless, &other] {
        fs::create_dir_all(dir).expect("dir");
    }
    for dir in [&bazel, &other] {
        fs::write(dir.join("A-server.jar"), "jar").expect("server jar");
    }
    for dir in [&bazel, &jarless, &other] {
        dx_test_scratch::set_modified(dir, old).expect("age");
    }
    let file = scratch.path().join("roots");
    let base_only = Server::new(1, 0, None, Some(project.join("ob")), None);
    for servers in [slice::from_ref(&base_only), &[]] {
        let roots = remember_roots(&file, &[], servers, None);
        assert_eq!(roots, slice::from_ref(&project));
        assert_eq!(install_roots(Vec::new(), servers), Vec::<PathBuf>::new());
    }
    let root_only = Server::new(2, 0, None, None, Some(project.clone()));
    let roots = install_roots(
        vec![scratch.path().join("default")],
        &[base_only, root_only],
    );
    assert_eq!(roots, [scratch.path().join("default"), project]);
    assert_eq!(scan_install_bases(&roots), slice::from_ref(&bazel));
}

pub(super) fn aged(path: &Path, secs: u64) {
    let file = File::options().write(true).open(path).expect("open");
    file.set_modified(
        time::UNIX_EPOCH
            .checked_add(Duration::from_secs(secs))
            .expect("time"),
    )
    .expect("set time");
}

#[test]
fn a_missing_lock_file_is_unknown_and_use_follows_the_newest_file() {
    let scratch = dx_test_scratch::tempdir("dx-wt-used-");
    let base = scratch.path().join("base");
    fs::create_dir_all(&base).expect("base");
    assert_eq!(output_base_idle(&base), None);
    assert_eq!(output_base_used(&base), None);
    fs::write(base.join("lock"), "").expect("lock");
    fs::write(base.join("command.log"), "").expect("log");
    aged(&base.join("lock"), 100);
    aged(&base.join("command.log"), 300);
    assert_eq!(output_base_used(&base), Some(300));
    let server = Server {
        pid: 1,
        rss_bytes: 0,
        workspace: None,
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    };
    assert_eq!(SYSTEM.server_idle(&server), None);
    assert_eq!(SYSTEM.server_last_used(&server), None);
}

#[cfg(target_os = "linux")]
mod linux {
    use crate::host::output_bases::output_base_idle;
    use std::fs;
    use std::fs::File;

    #[test]
    fn the_idle_probe_ignores_flock() {
        let scratch = dx_test_scratch::tempdir("dx-wt-idle-");
        let base = scratch.path().join("base");
        fs::create_dir_all(&base).expect("base");
        let lock = base.join("lock");
        fs::write(&lock, "").expect("lock");
        assert_eq!(output_base_idle(&base), Some(true));

        let flocked = File::open(&lock).expect("open");
        flocked.try_lock().expect("flock");
        assert_eq!(output_base_idle(&base), Some(true));
        drop(flocked);
        assert_eq!(output_base_idle(&base), Some(true));
    }
}
