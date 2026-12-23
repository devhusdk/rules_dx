use super::super::mounts::{OwnMounts, other_mounts, parse_mounts, seen_from_host, their_mounts};
use super::super::paths::resolved;
use super::super::{Foreign, INIT_PID_NAMESPACE, Processes, Seen};
use super::{by_lineage, lineage};
use dx_os_sys::process::acts_for;
use dx_process_core::procs;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::host) enum Fault {
    Anywhere,
    Foreign,
    Skip,
}

#[derive(Debug, Clone, Copy)]
pub(in crate::host) struct ProcOwner {
    pub(in crate::host) file_uid: Option<u32>,
    pub(in crate::host) permitted: Option<u64>,
    pub(in crate::host) real_uid: Option<u32>,
    pub(in crate::host) uid: u32,
}

impl ProcOwner {
    pub(in crate::host) fn read(proc_dir: &Path) -> Option<Self> {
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

    pub(in crate::host) fn shielded_from(&self, own: &Self) -> bool {
        let non_dumpable = self.file_uid.is_some_and(|uid| uid != self.uid);
        let more_capable = self
            .permitted
            .zip(own.permitted)
            .is_some_and(|(theirs, mine)| theirs & !mine != 0);
        non_dumpable || more_capable
    }
}

pub(in crate::host) fn scan() -> Processes {
    linux_scan(
        Path::new("/proc"),
        process::id(),
        INIT_PID_NAMESPACE.as_ref(),
    )
}

pub(in crate::host) fn sees_host_processes() -> bool {
    in_pid_namespace(Path::new("/proc"), INIT_PID_NAMESPACE.as_ref())
}

fn in_pid_namespace(proc_root: &Path, whole: &OsStr) -> bool {
    fs::read_link(proc_root.join("self").join("ns").join("pid"))
        .is_ok_and(|namespace| namespace.as_os_str() == whole)
}

pub(crate) fn linux_scan(proc_root: &Path, caller: u32, whole: &OsStr) -> Processes {
    if !in_pid_namespace(proc_root, whole) {
        return Processes::unknown();
    }
    let own_dir = proc_root.join("self");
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

fn linux_parent(proc_root: &Path, pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?;
    procs::parse_stat_parent(&stat).map(|(parent, _)| parent)
}

pub(in crate::host) fn linux_seen(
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

pub(in crate::host) fn parse_groups(status: &str) -> Vec<u32> {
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

pub(in crate::host) fn parse_real_uid(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

pub(in crate::host) fn parse_cap_prm(status: &str) -> Option<u64> {
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("CapPrm:"))?;
    u64::from_str_radix(line.trim(), 16).ok()
}

fn linux_paths(proc_dir: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    if fs::read_to_string(proc_dir.join("comm"))?.trim() == "git" {
        return Ok(None);
    }
    match task_paths(proc_dir) {
        Err(error) if error.kind() == ErrorKind::NotFound => thread_paths(proc_dir).map(Some),
        found => found.map(Some),
    }
}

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

pub(in crate::host) fn linux_fault(
    kind: ErrorKind,
    owner: Option<&ProcOwner>,
    own: &ProcOwner,
) -> Fault {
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

fn mapped_path(line: &str) -> Option<PathBuf> {
    let path = line.splitn(6, char::is_whitespace).nth(5)?.trim_start();
    path.starts_with('/').then(|| PathBuf::from(path))
}
