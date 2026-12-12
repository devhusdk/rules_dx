use super::Host;
use super::paths::resolved;
use core::cell::OnceCell;
#[cfg(unix)]
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Seen {
    Foreign(Foreign),
    Paths(Vec<PathBuf>),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Foreign {
    pub ids: Option<(u32, Vec<u32>)>,
    pub mounts: Vec<Mounted>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Mounted {
    pub path: PathBuf,
    pub writable: bool,
}

impl Mounted {
    #[must_use]
    #[inline]
    pub const fn new(path: PathBuf, writable: bool) -> Self {
        Self { path, writable }
    }

    fn reaches(&self, root: &Path, home: Option<&Path>) -> bool {
        self.path.starts_with(root)
            || (self.writable
                && root.starts_with(&self.path)
                && !home.is_some_and(|dir| dir.starts_with(&self.path)))
    }
}

impl Foreign {
    #[must_use]
    #[inline]
    pub fn new(uid: u32, groups: Vec<u32>, mounts: Vec<Mounted>) -> Self {
        Self {
            ids: (uid != 0).then_some((uid, groups)),
            mounts,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processes {
    ancestors: Vec<Seen>,
    seen: Option<Vec<Seen>>,
}

impl Processes {
    #[must_use]
    #[inline]
    pub fn inside(&self, dir: &Path) -> Option<bool> {
        verdict(self.seen.as_ref()?.iter().chain(&self.ancestors), dir)
    }

    #[must_use]
    #[inline]
    pub fn inside_besides_ancestors(&self, dir: &Path) -> Option<bool> {
        verdict(self.seen.as_ref()?.iter(), dir)
    }

    #[must_use]
    #[inline]
    pub const fn known(seen: Vec<Seen>) -> Self {
        Self {
            seen: Some(seen),
            ancestors: Vec::new(),
        }
    }

    #[must_use]
    #[inline]
    pub const fn unknown() -> Self {
        Self {
            seen: None,
            ancestors: Vec::new(),
        }
    }

    #[must_use]
    #[inline]
    pub fn with_ancestors(self, ancestors: Vec<Seen>) -> Self {
        Self { ancestors, ..self }
    }
}

pub(crate) struct Snapshot<'host> {
    host: &'host dyn Host,
    taken: OnceCell<Processes>,
}

impl<'host> Snapshot<'host> {
    pub(crate) fn inside(&self, dir: &Path) -> Option<bool> {
        self.taken().inside(dir)
    }

    pub(crate) fn inside_besides_ancestors(&self, dir: &Path) -> Option<bool> {
        self.taken().inside_besides_ancestors(dir)
    }

    pub(crate) fn new(host: &'host dyn Host) -> Self {
        Self {
            host,
            taken: OnceCell::new(),
        }
    }

    fn taken(&self) -> &Processes {
        self.taken.get_or_init(|| self.host.processes())
    }
}

#[cfg(unix)]
fn may_enter(uid: u32, groups: &[u32], dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    dir.ancestors().all(|step| {
        fs::metadata(step).map_or(true, |meta| {
            mode_lets_in(meta.mode(), (meta.uid(), meta.gid()), uid, groups)
        })
    })
}

#[cfg(unix)]
pub(super) fn mode_lets_in(
    mode: u32,
    (owner, group): (u32, u32),
    uid: u32,
    groups: &[u32],
) -> bool {
    let need = if owner == uid {
        0o100
    } else if groups.contains(&group) {
        0o010
    } else {
        0o001
    };
    mode & need == need
}

#[cfg(not(unix))]
const fn may_enter(_uid: u32, _groups: &[u32], _dir: &Path) -> bool {
    true
}

fn verdict<'seen>(seen: impl Iterator<Item = &'seen Seen>, dir: &Path) -> Option<bool> {
    let home = dx_process::home_dir().map(|home| resolved(&home));
    verdict_at(seen, dir, home.as_deref())
}

pub(super) fn verdict_at<'seen>(
    seen: impl Iterator<Item = &'seen Seen>,
    dir: &Path,
    home: Option<&Path>,
) -> Option<bool> {
    let root = resolved(dir);
    let mut unknown = false;
    for found in seen {
        match *found {
            Seen::Paths(ref paths) if paths.iter().any(|path| path.starts_with(&root)) => {
                return Some(true);
            }
            Seen::Foreign(ref other) => {
                if other
                    .mounts
                    .iter()
                    .any(|mounted| mounted.reaches(&root, home))
                {
                    return Some(true);
                }
                if other
                    .ids
                    .as_ref()
                    .is_some_and(|&(uid, ref groups)| may_enter(uid, groups, &root))
                {
                    unknown = true;
                }
            }
            Seen::Unknown => unknown = true,
            Seen::Paths(_) => {}
        }
    }
    (!unknown).then_some(false)
}
