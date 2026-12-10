#[cfg(unix)]
use crate::staged::Scratch;
use dx_plan::args::Command;
use dx_plan::slots::Phase;
use dx_plan::slots::Stop;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::fs::Permissions;
#[test]
fn stop_of_reports_the_holder_once_then_the_signal() {
    let (mut err, mut events) = (Vec::new(), Vec::new());
    let mut gate = super::SlotGate {
        err: &mut err,
        events: &mut events,
        phase: Phase::new(Command::Update),
        busy: Some("pid 7".to_owned()),
    };
    assert_eq!(super::stop_of(&mut gate, 1), Stop::Busy("pid 7".to_owned()));
    assert_eq!(super::stop_of(&mut gate, 130), Stop::Signal(130));
}

#[cfg(unix)]
#[test]
fn scratch_removal_survives_a_read_only_module_cache() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = Scratch::create("readonly").expect("scratch");
    let dir = scratch.0.join("gomodcache/pkg/mod");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(dir.join("f.go"), "package f\n").expect("file");
    fs::set_permissions(&dir, Permissions::from_mode(0o500)).expect("chmod");
    let path = scratch.0.clone();
    drop(scratch);
    assert!(!path.exists(), "{path:?}");
}
