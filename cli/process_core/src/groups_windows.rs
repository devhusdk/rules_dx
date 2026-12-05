use crate::procs;

pub(super) fn group_alive(_pgid: i32) -> bool {
    false
}

pub(super) fn namespace() -> String {
    "-".to_owned()
}

pub(super) fn cmdline(_pgid: i32) -> String {
    String::new()
}

pub(super) fn start_time(pid: i32) -> Option<String> {
    procs::start_time(u32::try_from(pid).ok()?)
}

pub(super) fn own_groups() -> Vec<i32> {
    Vec::new()
}

pub(super) fn boot_id() -> String {
    "-".to_owned()
}

pub(super) fn leader(_pid: i32) -> super::Leader {
    super::Leader::Unknown
}
