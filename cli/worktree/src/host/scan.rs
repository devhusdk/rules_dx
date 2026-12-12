#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::Foreign;
#[cfg(target_os = "linux")]
use super::INIT_PID_NAMESPACE;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::LINEAGE_LIMIT;
use super::Processes;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::Seen;
#[cfg(target_os = "linux")]
use super::mounts::{OwnMounts, other_mounts, parse_mounts, seen_from_host, their_mounts};
#[cfg(target_os = "linux")]
use super::paths::resolved;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use core::iter;
#[cfg(target_os = "macos")]
use dx_os_sys::macos::{Unread, all_pids, open_paths, parent_and_name};
#[cfg(target_os = "linux")]
use dx_os_sys::process::acts_for;
#[cfg(target_os = "linux")]
use dx_process_core::procs;
#[cfg(target_os = "linux")]
use std::ffi::OsStr;
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::io;
#[cfg(target_os = "linux")]
use std::io::ErrorKind;
#[cfg(target_os = "linux")]
use std::os::unix::fs::MetadataExt as _;
#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process;

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    Anywhere,
    Foreign,
    Skip,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
type Found = Vec<(u32, Seen)>;

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy)]
pub(super) struct ProcOwner {
    pub(super) file_uid: Option<u32>,
    pub(super) permitted: Option<u64>,
    pub(super) real_uid: Option<u32>,
    pub(super) uid: u32,
}

#[cfg(target_os = "linux")]
impl ProcOwner {
    pub(super) fn read(proc_dir: &Path) -> Option<Self> {
        let uid = fs::metadata(proc_dir).ok()?.uid();
        let status = proc_dir.join("status");
        let text = fs::read_to_string(&status).ok();
        Some(Self {
            uid,
            real_uid: text.as_deref().and_then(parse_real_uid),
            file_uid: fs::metadata(&status).ok().map(|meta| meta.uid()),
            permitted: text.as_deref().and_then(parse_cap_prm),
        })
    }

    fn same_user(&self, own: &Self) -> bool {
        acts_for(self.uid, self.real_uid, own.uid)
    }

    pub(super) fn shielded_from(&self, own: &Self) -> bool {
        let non_dumpable = self.file_uid.is_some_and(|uid| uid != self.uid);
        let more_capable = self
            .permitted
            .zip(own.permitted)
            .is_some_and(|(theirs, mine)| theirs & !mine != 0);
        non_dumpable || more_capable
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn lineage(pid: u32, parent: impl Fn(u32) -> Option<u32>) -> impl Iterator<Item = u32> {
    iter::successors(Some(pid), move |current| {
        parent(*current).filter(|next| *next != 0 && next != current)
    })
    .take(LINEAGE_LIMIT)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn by_lineage(found: impl Iterator<Item = (u32, Seen)>, ancestors: &[u32]) -> Processes {
    let (lineage_seen, others): (Found, Found) =
        found.partition(|&(pid, _)| ancestors.contains(&pid));
    let seen_only = |pairs: Found| pairs.into_iter().map(|(_, seen)| seen).collect();
    Processes::known(seen_only(others)).with_ancestors(seen_only(lineage_seen))
}

#[cfg(target_os = "linux")]
pub(super) fn scan() -> Processes {
    linux_scan(
        Path::new("/proc"),
        process::id(),
        INIT_PID_NAMESPACE.as_ref(),
    )
}

#[cfg(target_os = "linux")]
pub(crate) fn linux_scan(proc_root: &Path, caller: u32, whole: &OsStr) -> Processes {
    let own_dir = proc_root.join("self");
    if !fs::read_link(own_dir.join("ns").join("pid"))
        .is_ok_and(|namespace| namespace.as_os_str() == whole)
    {
        return Processes::unknown();
    }
    let Ok(own_mountinfo) = fs::read_to_string(own_dir.join("mountinfo")) else {
        return Processes::unknown();
    };
    if !lists_every_process(&own_mountinfo, proc_root) {
        return Processes::unknown();
    }
    let caller_dir = proc_root.join(caller.to_string());
    let Some(own) = ProcOwner::read(&caller_dir) else {
        return Processes::unknown();
    };
    let own_mounts = parse_mounts(&own_mountinfo);
    let own_namespace = fs::read_link(own_dir.join("ns").join("mnt")).ok();
    let Ok(entries) = fs::read_dir(proc_root) else {
        return Processes::unknown();
    };
    let ancestors: Vec<u32> = lineage(caller, |pid| linux_parent(proc_root, pid))
        .skip(1)
        .collect();
    let found = entries
        .flatten()
        .filter_map(|entry| {
            let file_name = entry.file_name();
            let name = file_name.to_str()?;
            name.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| name.parse::<u32>().ok())
                .flatten()
        })
        .filter(|pid| *pid != caller)
        .filter_map(|pid| {
            let mounts = OwnMounts {
                mounts: &own_mounts,
                namespace: own_namespace.as_deref(),
            };
            Some((pid, linux_seen(proc_root, pid, &own, &mounts)?))
        });
    by_lineage(found, &ancestors)
}

#[cfg(target_os = "linux")]
fn lists_every_process(mountinfo: &str, proc_root: &Path) -> bool {
    mountinfo
        .lines()
        .filter_map(|line| {
            let (mount, filesystem) = line.split_once(" - ")?;
            let point = mount.split(' ').nth(4)?;
            let mut fields = filesystem.split(' ');
            let kind = fields.next()?;
            let options = fields.nth(1)?;
            (kind == "proc" && Path::new(point) == proc_root).then_some(options)
        })
        .next_back()
        .is_some_and(|options| {
            options
                .split(',')
                .filter_map(|option| option.strip_prefix("hidepid="))
                .all(|level| matches!(level, "0" | "off"))
        })
}

#[cfg(target_os = "linux")]
fn linux_parent(proc_root: &Path, pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?;
    procs::parse_stat_parent(&stat).map(|(parent, _)| parent)
}

#[cfg(target_os = "linux")]
pub(super) fn linux_seen(
    proc_root: &Path,
    pid: u32,
    own: &ProcOwner,
    mounts: &OwnMounts<'_>,
) -> Option<Seen> {
    let proc_dir = proc_root.join(pid.to_string());
    match linux_paths(&proc_dir) {
        Ok(None) => None,
        Ok(Some(paths)) => Some(match their_mounts(&proc_dir, mounts) {
            Ok(None) => Seen::Paths(paths),
            Ok(Some(theirs)) => {
                let mut found: Vec<PathBuf> = paths
                    .into_iter()
                    .map(|path| {
                        seen_from_host(&path, &theirs, mounts.mounts)
                            .map_or(path, |host| resolved(&host))
                    })
                    .collect();
                found.extend(
                    other_mounts(&theirs, mounts)
                        .into_iter()
                        .map(|mounted| mounted.path),
                );
                Seen::Paths(found)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => return None,
            Err(_) => Seen::Unknown,
        }),
        Err(error) => {
            let target = ProcOwner::read(&proc_dir);
            match linux_fault(error.kind(), target.as_ref(), own) {
                Fault::Skip => None,
                Fault::Anywhere => Some(Seen::Unknown),
                Fault::Foreign => {
                    let uid = target?.uid;
                    let read = fs::read_to_string(proc_dir.join("status"))
                        .map(|status| parse_groups(&status));
                    match read.and_then(|ids| Ok((ids, their_mounts(&proc_dir, mounts)?))) {
                        Ok((ids, theirs)) => {
                            let found = theirs
                                .map(|seen| other_mounts(&seen, mounts))
                                .unwrap_or_default();
                            Some(Seen::Foreign(Foreign::new(uid, ids, found)))
                        }
                        Err(failure) if failure.kind() == ErrorKind::NotFound => None,
                        Err(_) => Some(Seen::Unknown),
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn parse_groups(status: &str) -> Vec<u32> {
    let field = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap_or_default()
    };
    field("Gid:")
        .split_whitespace()
        .nth(1)
        .into_iter()
        .chain(field("Groups:").split_whitespace())
        .filter_map(|group| group.parse().ok())
        .collect()
}

#[cfg(target_os = "linux")]
pub(super) fn parse_real_uid(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

#[cfg(target_os = "linux")]
pub(super) fn parse_cap_prm(status: &str) -> Option<u64> {
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("CapPrm:"))?;
    u64::from_str_radix(line.trim(), 16).ok()
}

#[cfg(target_os = "linux")]
fn linux_paths(proc_dir: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    if fs::read_to_string(proc_dir.join("comm"))?.trim() == "git" {
        return Ok(None);
    }
    match task_paths(proc_dir) {
        Err(error) if error.kind() == ErrorKind::NotFound => thread_paths(proc_dir).map(Some),
        found => found.map(Some),
    }
}

#[cfg(target_os = "linux")]
fn thread_paths(proc_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for task in fs::read_dir(proc_dir.join("task"))? {
        match task_paths(&task?.path()) {
            Ok(found) => paths.extend(found),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    if paths.is_empty() {
        return Err(ErrorKind::NotFound.into());
    }
    Ok(paths)
}

#[cfg(target_os = "linux")]
fn task_paths(task_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = vec![fs::read_link(task_dir.join("cwd"))?];
    for fd in fs::read_dir(task_dir.join("fd"))? {
        match fs::read_link(fd?.path()) {
            Ok(path) => paths.push(path),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    let maps = fs::read_to_string(task_dir.join("maps"))?;
    paths.extend(maps.lines().filter_map(mapped_path));
    Ok(paths)
}

#[cfg(target_os = "linux")]
pub(super) fn linux_fault(kind: ErrorKind, owner: Option<&ProcOwner>, own: &ProcOwner) -> Fault {
    let Some(target) = owner else {
        return Fault::Skip;
    };
    if kind == ErrorKind::NotFound {
        return Fault::Skip;
    }
    if kind != ErrorKind::PermissionDenied {
        return Fault::Anywhere;
    }
    if !target.same_user(own) {
        Fault::Foreign
    } else if target.uid == own.uid && target.shielded_from(own) {
        Fault::Skip
    } else {
        Fault::Anywhere
    }
}

#[cfg(target_os = "linux")]
fn mapped_path(line: &str) -> Option<PathBuf> {
    let path = line.splitn(6, char::is_whitespace).nth(5)?.trim_start();
    path.starts_with('/').then(|| PathBuf::from(path))
}

#[cfg(target_os = "macos")]
pub(super) fn scan() -> Processes {
    let Some(pids) = all_pids() else {
        return Processes::unknown();
    };
    let caller = process::id();
    let parent = |pid: u32| parent_and_name(i32::try_from(pid).ok()?).map(|(ppid, _)| ppid);
    let ancestors: Vec<u32> = lineage(caller, parent).skip(1).collect();
    let found = pids.into_iter().filter_map(|pid| {
        let number = u32::try_from(pid).ok().filter(|number| *number != caller)?;
        if parent_and_name(pid).is_some_and(|(_, name)| name == "git") {
            return None;
        }
        match open_paths(pid) {
            Ok(paths) => Some((number, Seen::Paths(paths))),
            Err(Unread::Foreign { gid, uid }) => Some((
                number,
                Seen::Foreign(Foreign::new(uid, vec![gid], Vec::new())),
            )),
            Err(Unread::Gone) => None,
            Err(_) => Some((number, Seen::Unknown)),
        }
    });
    by_lineage(found, &ancestors)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) const fn scan() -> Processes {
    Processes::unknown()
}
