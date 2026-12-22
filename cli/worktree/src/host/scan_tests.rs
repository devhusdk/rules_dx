use super::mounts::OwnMounts;
use super::paths::resolved;
use super::scan::linux::{
    Fault, ProcOwner, linux_fault, linux_scan, linux_seen, parse_cap_prm, parse_groups,
    parse_real_uid, scan,
};
use super::{INIT_PID_NAMESPACE, Processes};
use crate::tests::scan_own_namespace;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process;
use std::process::{Command, Stdio};

const OWN: ProcOwner = ProcOwner {
    uid: 1000,
    real_uid: Some(1000),
    file_uid: Some(1000),
    permitted: Some(0),
};

struct FakeProc {
    root: PathBuf,
}

impl FakeProc {
    fn caller(&self, pid: u32, parent: u32, cwd: Option<&Path>) -> PathBuf {
        let dir = self.process(pid, parent, cwd);
        symlink(pid.to_string(), self.root.join("self")).expect("self");
        dir
    }

    fn mount(&self, dir: &Path, options: &str) {
        let mounts = format!(
            "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n22 1 0:5 / {} rw,nosuid - proc proc {options}\n",
            self.root.display()
        );
        fs::write(dir.join("mountinfo"), mounts).expect("mountinfo");
    }

    fn process(&self, pid: u32, parent: u32, cwd: Option<&Path>) -> PathBuf {
        let dir = self.root.join(pid.to_string());
        fs::create_dir_all(dir.join("fd")).expect("fds");
        fs::write(dir.join("comm"), "app\n").expect("comm");
        fs::write(dir.join("maps"), "").expect("maps");
        fs::write(dir.join("stat"), format!("{pid} (app) S {parent} 1 1 0\n")).expect("stat");
        fs::write(
            dir.join("status"),
            "Uid:\t1000\t1000\t1000\t1000\nCapPrm:\t0\n",
        )
        .expect("status");
        fs::create_dir_all(dir.join("ns")).expect("ns");
        symlink(INIT_PID_NAMESPACE, dir.join("ns").join("pid")).expect("ns");
        if let Some(target) = cwd {
            symlink(target, dir.join("cwd")).expect("cwd");
        }
        self.mount(&dir, "rw");
        dir
    }
}

#[test]
fn a_process_working_below_a_directory_is_found() {
    let dir = dx_test_scratch::tempdir("dx-worktree-host-");
    let sub = dir.path().join("sub");
    fs::create_dir_all(&sub).expect("sub");
    let scan = || scan_own_namespace(process::id());
    assert_ne!(scan().inside(dir.path()), Some(true));
    let mut child = dx_test_scratch::KillOnDrop::new(
        Command::new(dx_testing::process_probe())
            .arg("--hold")
            .stdin(Stdio::null())
            .current_dir(&sub)
            .spawn()
            .expect("spawn"),
    );
    let found = scan().inside(dir.path());
    child.stop().expect("stop");
    assert_eq!(found, Some(true));
    assert_ne!(scan().inside(dir.path()), Some(true));
}

#[test]
fn the_groups_are_read_from_the_status_text() {
    let status =
        "Uid:\t1001\t1001\t1001\t1001\nGid:\t1001\t1002\t1002\t1002\nGroups:\t4 27 1001 \n";
    assert_eq!(parse_groups(status), vec![1002, 4, 27, 1001]);
    assert_eq!(parse_groups("Name:\tx\n"), Vec::<u32>::new());
}

#[test]
fn a_denied_process_is_judged_by_its_owner() {
    let denied = ErrorKind::PermissionDenied;
    let foreign = ProcOwner {
        uid: 1001,
        real_uid: Some(1001),
        file_uid: Some(1001),
        ..OWN
    };
    let non_dumpable = ProcOwner {
        file_uid: Some(0),
        ..OWN
    };
    let more_capable = ProcOwner {
        permitted: Some(1u64 << 35u32),
        ..OWN
    };
    let unreadable_status = ProcOwner {
        file_uid: None,
        permitted: None,
        ..OWN
    };
    let sudo = ProcOwner {
        uid: 0,
        real_uid: Some(1000),
        file_uid: Some(0),
        permitted: Some(u64::MAX),
    };
    let root_owned = ProcOwner {
        real_uid: Some(0),
        ..sudo
    };
    let cases = [
        (denied, Some(&OWN), &OWN, Fault::Anywhere),
        (denied, Some(&unreadable_status), &OWN, Fault::Anywhere),
        (denied, Some(&foreign), &OWN, Fault::Foreign),
        (denied, Some(&non_dumpable), &OWN, Fault::Skip),
        (denied, Some(&more_capable), &OWN, Fault::Skip),
        (denied, Some(&more_capable), &more_capable, Fault::Anywhere),
        (denied, Some(&sudo), &OWN, Fault::Anywhere),
        (denied, Some(&root_owned), &OWN, Fault::Foreign),
        (ErrorKind::NotFound, Some(&OWN), &OWN, Fault::Skip),
        (ErrorKind::Other, Some(&OWN), &OWN, Fault::Anywhere),
        (ErrorKind::Other, None, &OWN, Fault::Skip),
    ];
    for (kind, target, own, want) in cases {
        assert_eq!(linux_fault(kind, target, own), want, "{kind:?} {target:?}");
    }
}

#[test]
fn the_scan_leaves_out_the_caller_and_sets_its_ancestors_apart() {
    let scratch = dx_test_scratch::tempdir("dx-wt-lineage-");
    let released = scratch.path().join("pool/3");
    let other = scratch.path().join("pool/4");
    fs::create_dir_all(&released).expect("released");
    fs::create_dir_all(&other).expect("other");
    let proc = FakeProc {
        root: scratch.path().join("proc"),
    };
    let _init = proc.process(1, 0, Some(Path::new("/")));
    let _shell = proc.process(50, 1, Some(&released));
    let _dx = proc.caller(100, 50, Some(&other));
    let _neighbour = proc.process(200, 1, Some(&other.join("src")));
    let scan = linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref());
    assert_eq!(scan.inside_besides_ancestors(&released), Some(false));
    assert_eq!(scan.inside(&released), Some(true));
    assert_eq!(scan.inside(&other), Some(true));
    fs::remove_dir_all(proc.root.join("200")).expect("neighbour exits");
    assert_eq!(
        linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&other),
        Some(false)
    );
    let _child = proc.process(101, 100, Some(&released));
    let with_child = linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref());
    assert_eq!(with_child.inside_besides_ancestors(&released), Some(true));
}

#[test]
fn a_mount_through_a_symlink_counts_where_the_link_points() {
    let scratch = dx_test_scratch::tempdir("dx-wt-mountlink-");
    let slot = resolved(&scratch.path().join("pool/3"));
    fs::create_dir_all(slot.join("src")).expect("slot");
    let link = scratch.path().join("alias");
    symlink(&slot, &link).expect("alias");
    let proc = FakeProc {
        root: scratch.path().join("proc"),
    };
    let _init = proc.process(1, 0, Some(Path::new("/")));
    let _dx = proc.caller(100, 1, Some(Path::new("/")));
    let container = proc.process(200, 1, Some(Path::new("/")));
    fs::write(
        container.join("mountinfo"),
        format!(
            "1 0 0:90 / / rw - overlay overlay rw\n2 1 8:1 {} /work rw - ext4 /dev/sda1 rw\n",
            link.join("src").display()
        ),
    )
    .expect("container mounts");
    assert_eq!(
        linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&slot),
        Some(true)
    );
}

#[test]
fn an_own_process_in_another_mount_namespace_counts_where_its_paths_lead_on_the_host() {
    let scratch = dx_test_scratch::tempdir("dx-wt-ownns-");
    let slot = resolved(&scratch.path().join("pool/3"));
    fs::create_dir_all(slot.join("src")).expect("slot");
    let proc = FakeProc {
        root: scratch.path().join("proc"),
    };
    let _init = proc.process(1, 0, Some(Path::new("/")));
    let _dx = proc.caller(100, 1, Some(Path::new("/")));
    let pool = scratch.path().join("pool");
    let cases = [
        (
            "/src/3/src",
            format!("2 1 8:1 {} /src rw - ext4 /dev/sda1 rw\n", pool.display()),
            true,
        ),
        (
            "/src/30",
            format!("2 1 8:1 {} /src rw - ext4 /dev/sda1 rw\n", pool.display()),
            false,
        ),
        (
            "/",
            format!(
                "2 1 8:1 {0} {0} rw - ext4 /dev/sda1 rw\n",
                scratch.path().display()
            ),
            false,
        ),
    ];
    for (cwd, binds, want) in cases {
        let container = proc.process(200, 1, Some(Path::new(cwd)));
        fs::write(
            container.join("mountinfo"),
            format!("1 0 0:90 / / rw - overlay overlay rw\n{binds}"),
        )
        .expect("container mounts");
        assert_eq!(
            linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&slot),
            Some(want),
            "{cwd}"
        );
        fs::remove_dir_all(&container).expect("exit");
    }
}

#[test]
fn a_scan_from_inside_a_pid_namespace_cannot_tell() {
    let scratch = dx_test_scratch::tempdir("dx-wt-pidns-");
    let free = scratch.path().join("pool/3");
    fs::create_dir_all(&free).expect("free");
    let proc = FakeProc {
        root: scratch.path().join("proc"),
    };
    let _init = proc.process(1, 0, Some(Path::new("/")));
    let dx = proc.caller(100, 1, Some(Path::new("/")));
    assert_eq!(
        linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
        Some(false)
    );
    let namespace = dx.join("ns").join("pid");
    fs::remove_file(&namespace).expect("host namespace");
    symlink("pid:[4026532999]", &namespace).expect("sandbox namespace");
    assert_eq!(
        linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
        None
    );
    fs::remove_file(&namespace).expect("sandbox namespace");
    assert_eq!(
        linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
        None
    );
}

#[test]
fn the_namespace_is_read_from_this_process_not_from_its_pid() {
    let scratch = dx_test_scratch::tempdir("dx-wt-selfns-");
    let free = scratch.path().join("pool/3");
    fs::create_dir_all(&free).expect("free");
    let proc = FakeProc {
        root: scratch.path().join("proc"),
    };
    let _init = proc.process(1, 0, Some(Path::new("/")));
    let _host_pid = proc.process(100, 1, Some(Path::new("/")));
    let own = proc.root.join("self");
    fs::create_dir_all(own.join("ns")).expect("self");
    symlink("pid:[4026532999]", own.join("ns").join("pid")).expect("sandbox namespace");
    proc.mount(&own, "rw");
    assert_eq!(
        linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
        None
    );
}

#[test]
fn a_proc_mount_that_hides_processes_cannot_tell() {
    let scratch = dx_test_scratch::tempdir("dx-wt-hidepid-");
    let free = scratch.path().join("pool/3");
    fs::create_dir_all(&free).expect("free");
    let proc = FakeProc {
        root: scratch.path().join("proc"),
    };
    let _init = proc.process(1, 0, Some(Path::new("/")));
    let dx = proc.caller(100, 1, Some(Path::new("/")));
    let cases = [
        ("rw", Some(false)),
        ("rw,hidepid=0", Some(false)),
        ("rw,hidepid=off", Some(false)),
        ("rw,hidepid=1", None),
        ("rw,hidepid=2,gid=10", None),
        ("rw,hidepid=invisible", None),
        ("rw,hidepid=noaccess", None),
        ("rw,hidepid=ptraceable", None),
    ];
    for (options, want) in cases {
        proc.mount(&dx, options);
        assert_eq!(
            linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
            want,
            "{options}"
        );
    }
    fs::write(dx.join("mountinfo"), "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n").expect("no proc");
    assert_eq!(
        linux_scan(&proc.root, 100, INIT_PID_NAMESPACE.as_ref()).inside(&free),
        None
    );
}

#[test]
fn the_real_uid_is_read_from_the_status_text() {
    let status = "Name:\tsudo\nUid:\t1000\t0\t0\t0\nGid:\t1000\t1000\t1000\t1000\n";
    assert_eq!(parse_real_uid(status), Some(1000));
    assert_eq!(parse_real_uid("Uid:\tx\n"), None);
    assert_eq!(parse_real_uid("Name:\tx\n"), None);
}

#[test]
fn a_process_whose_only_live_thread_works_in_a_directory_blocks_release() {
    let scratch = dx_test_scratch::tempdir("dx-wt-threads-");
    let slot = scratch.path().join("pool/3");
    fs::create_dir_all(slot.join("src")).expect("slot");
    let proc_root = scratch.path().join("proc");
    let proc_dir = proc_root.join("77");
    let leader = proc_dir.join("task/77");
    let worker = proc_dir.join("task/78");
    fs::create_dir_all(&leader).expect("leader");
    fs::create_dir_all(worker.join("fd")).expect("worker fds");
    fs::write(proc_dir.join("comm"), "app\n").expect("comm");
    fs::write(worker.join("maps"), "").expect("maps");
    fs::write(proc_dir.join("mountinfo"), "").expect("mountinfo");
    symlink(slot.join("src"), worker.join("cwd")).expect("cwd");
    let mounts = OwnMounts {
        mounts: &[],
        namespace: None,
    };
    let seen = linux_seen(&proc_root, 77, &OWN, &mounts)
        .into_iter()
        .collect();
    assert_eq!(Processes::known(seen).inside(&slot), Some(true));
    fs::remove_file(worker.join("cwd")).expect("thread exits");
    assert_eq!(linux_seen(&proc_root, 77, &OWN, &mounts), None);
}

#[test]
fn the_capability_mask_is_read_from_the_status_text() {
    let status = "Name:\tsystemd\nCapInh:\t0000000800000000\nCapPrm:\t0000000800000000\n";
    assert_eq!(parse_cap_prm(status), Some(1u64 << 35u32));
    assert_eq!(parse_cap_prm("CapPrm:\tzz\n"), None);
    assert_eq!(parse_cap_prm("Name:\tx\n"), None);
}

#[test]
fn the_own_process_reads_as_its_own_user_and_not_shielded() {
    let own = ProcOwner::read(Path::new("/proc/self")).expect("own");
    assert_eq!(own.file_uid, Some(own.uid));
    assert_ne!(own.permitted, None);
    assert!(!own.shielded_from(&own));
}

#[test]
fn a_git_process_working_in_a_directory_is_ignored() {
    let dir = dx_test_scratch::tempdir("dx-worktree-host-");
    let bin = dx_test_scratch::tempdir("dx-worktree-host-");
    let git = bin.path().join("git");
    symlink(dx_testing::process_probe(), &git).expect("link");
    let mut child = dx_test_scratch::KillOnDrop::new(
        Command::new(&git)
            .arg("--hold")
            .stdin(Stdio::null())
            .current_dir(dir.path())
            .spawn()
            .expect("spawn"),
    );
    let found = scan().inside(dir.path());
    child.stop().expect("stop");
    assert_ne!(found, Some(true));
}
