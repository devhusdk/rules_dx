use super::bazelisk::Bazelisk;
use core::time::Duration;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;

mod disk_usage;
mod downloads;
mod footprint;
#[cfg(target_os = "linux")]
mod mounts;
mod output_bases;
mod paths;
mod processes;
mod roots;
mod scan;
mod servers;
mod system;

#[cfg(test)]
mod disk_usage_tests;
#[cfg(test)]
mod downloads_tests;
#[cfg(all(test, target_os = "linux"))]
mod footprint_tests;
#[cfg(all(test, target_os = "linux"))]
mod mounts_tests;
#[cfg(test)]
mod output_bases_tests;
#[cfg(test)]
mod paths_tests;
#[cfg(test)]
mod processes_tests;
#[cfg(test)]
mod roots_tests;
#[cfg(all(test, target_os = "linux"))]
mod scan_tests;
#[cfg(test)]
mod servers_tests;
#[cfg(test)]
mod system_tests;

pub(crate) use self::downloads::{download_stores, download_used, scan_downloads};
pub use self::output_bases::has_output_base;
pub(crate) use self::output_bases::{
    aside_path, find_output_bases, has_owner, install_name, is_aside, is_install, is_moved,
    linked_output_bases, moved_path, scan_install_bases, scan_output_bases,
};
pub use self::paths::same_path;
pub(crate) use self::paths::{is_gone, path_key, resolved};
pub(crate) use self::processes::Snapshot;
pub use self::processes::{Foreign, Mounted, Processes, Seen};
pub use self::roots::{default_output_roots, rc_output_roots};
#[cfg(all(test, target_os = "linux"))]
pub(crate) use self::scan::linux::linux_scan;
pub use self::servers::{hold, nested};
pub(crate) use dx_process::DiskSpace;

pub const MAX_SLOTS_ENV: &str = "DX_WORKTREE_MAX_SLOTS";
const DEFAULT_MAX_SLOTS: usize = 24;

pub(crate) const INSTALL_BASE_MIN_AGE: Duration = Duration::from_secs(3600);

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(15);

const EXIT_WAIT: Duration = Duration::from_secs(5);

#[cfg(any(target_os = "linux", target_os = "macos"))]
const LINEAGE_LIMIT: usize = 4096;

pub const SYSTEM: System = System;

const DEFAULT_RAM_PERCENT: u64 = 25;

const ROOTS_FILE: &str = "output-roots";
const REPOSITORY_CACHES_FILE: &str = "repository-caches";

#[cfg(target_os = "linux")]
const INIT_PID_NAMESPACE: &str = "pid:[4026531836]";

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Server {
    pub heap_ceiling: Option<Heap>,
    pub install_base: Option<PathBuf>,
    pub output_base: Option<PathBuf>,
    pub output_user_root: Option<PathBuf>,
    pub pid: u32,
    pub rss_bytes: u64,
    pub workspace: Option<PathBuf>,
}

impl Server {
    #[must_use]
    #[inline]
    pub const fn new(
        pid: u32,
        rss_bytes: u64,
        workspace: Option<PathBuf>,
        output_base: Option<PathBuf>,
        output_user_root: Option<PathBuf>,
    ) -> Self {
        Self {
            heap_ceiling: None,
            install_base: None,
            output_base,
            output_user_root,
            pid,
            rss_bytes,
            workspace,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Heap {
    Bytes(u64),
    RamPercent(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutputBase {
    pub dir: PathBuf,
    pub workspace: PathBuf,
}

pub trait Host: Sync {
    fn base_last_used(&self, dir: &Path) -> Option<u64>;
    fn bazel_shutdown(&self, workspace: &Path) -> bool;
    fn bazelisk(&self) -> Option<Bazelisk>;
    fn boot_id(&self) -> Option<String>;

    fn config_output_roots(&self) -> Vec<PathBuf>;

    fn disk_bytes(&self, path: &Path) -> u64;

    fn disk_cache(&self) -> Option<PathBuf>;
    fn disk_space(&self, path: &Path) -> Option<DiskSpace>;
    fn install_roots(&self, servers: &[Server]) -> Vec<PathBuf>;
    fn interrupted(&self) -> Option<i32>;
    #[inline]
    fn linger_wait(&self) -> Duration {
        EXIT_WAIT
    }
    #[inline]
    fn pause(&self, step: Duration) {
        thread::sleep(step);
    }
    #[inline]
    fn max_slots(&self) -> usize {
        DEFAULT_MAX_SLOTS
    }
    fn memory_available(&self) -> Option<u64>;
    fn memory_total(&self) -> Option<u64>;
    fn move_tree(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn now(&self) -> u64;
    fn output_roots(&self, servers: &[Server]) -> Vec<PathBuf>;
    fn process_alive(&self, pid: u32) -> bool;
    fn process_hidden(&self, pid: u32) -> bool;
    fn process_start(&self, pid: u32) -> Option<String>;
    fn processes(&self) -> Processes;
    fn remove_tree(&self, path: &Path) -> io::Result<()>;
    fn repository_caches(&self, workspaces: &[PathBuf]) -> Vec<PathBuf>;
    fn server_footprint(&self, server: &Server) -> u64;
    fn server_idle(&self, server: &Server) -> Option<bool>;
    fn server_last_used(&self, server: &Server) -> Option<u64>;
    fn servers(&self) -> Vec<Server>;
    #[inline]
    fn servers_checked(&self) -> Option<Vec<Server>> {
        self.servers_known().then(|| self.servers())
    }
    fn servers_known(&self) -> bool;
    fn shutdown_server(&self, server: &Server) -> bool;
    fn slot_rc(&self, checkout: &Path) -> Vec<String>;
    fn unseen_servers(&self) -> UnseenServers;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnseenServers {
    Any,
    InLinuxContainers,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Download {
    pub bytes: u64,
    pub cache: PathBuf,
    pub dir: PathBuf,
    pub used: u64,
}

impl Download {
    #[must_use]
    #[inline]
    pub const fn new(bytes: u64, cache: PathBuf, dir: PathBuf, used: u64) -> Self {
        Self {
            bytes,
            cache,
            dir,
            used,
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct System;
