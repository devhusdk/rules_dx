use super::disk_usage::{du_bytes, walk_bytes};
use super::footprint::{descendant_bytes, swap_bytes};
use super::output_bases::{output_base_idle, output_base_used};
use super::roots::{
    default_output_roots, install_roots, rc_output_roots, remember_dirs, remember_roots,
};
use super::scan::{scan, sees_host_processes, unseen_servers};
#[cfg(windows)]
use super::servers::server_from;
use super::servers::{find_bazel, shutdown_argv, shutdown_spec};
#[cfg(unix)]
use super::servers::{list_servers, parse_servers};
use super::{
    DEFAULT_MAX_SLOTS, DiskSpace, EXIT_WAIT, Host, Processes, REPOSITORY_CACHES_FILE, ROOTS_FILE,
    SHUTDOWN_TIMEOUT, Server, System, UnseenServers,
};
use crate::bazelisk::Bazelisk;
use crate::ops::without_slot_block;
use dx_atomic_fs::path_io;
use dx_os_sys::exit;
use dx_path::host::Os;
use dx_path::state::USER_BAZELRC;
use dx_process::{rc, slot_pool};
use dx_process_core::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, EnvPolicy, SpawnSpec, run_within_until,
};
use dx_process_core::procs;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time;
use std::time::SystemTime;

impl Host for System {
    #[inline]
    fn base_last_used(&self, dir: &Path) -> Option<u64> {
        output_base_used(dir)
    }

    #[inline]
    fn bazel_shutdown(&self, workspace: &Path) -> bool {
        let Some(bazel) = find_bazel() else {
            return false;
        };
        let spec = shutdown_spec(&bazel, rc::current().startup_opts(), workspace);
        run_within_until(&spec, CleanupBudget::STANDARD, &dx_process_core::interrupted)
            .is_ok_and(|outcome| {
                matches!(outcome, ChildOutcome::Finished { exit, stderr: _stderr, stdout: _stdout } if exit.code() == Some(0i32))
            })
    }

    #[inline]
    fn bazelisk(&self) -> Option<Bazelisk> {
        crate::bazelisk::from_env(&|name| env::var(name).ok(), Os::host())
    }

    #[inline]
    fn boot_id(&self) -> Option<String> {
        procs::boot_id()
    }

    #[inline]
    fn config_output_roots(&self) -> Vec<PathBuf> {
        let mut roots = default_output_roots(&|name| env::var(name).ok(), Os::host());
        if let Ok(workspace) = env::current_dir() {
            let mut files = vec![workspace.join(".bazelrc")];
            if let Some(home) = dx_host_env::home_path_with(|name| env::var(name).ok()) {
                files.push(home.join(".bazelrc"));
            }
            for root in rc_output_roots(files, &workspace) {
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        roots
    }

    #[inline]
    fn disk_bytes(&self, path: &Path) -> u64 {
        let stop: &dyn Fn() -> Option<i32> = &dx_process_core::interrupted;
        if cfg!(unix)
            && let Some(bytes) = du_bytes(path, stop)
        {
            return bytes;
        }
        if stop().is_some() {
            return 0;
        }
        walk_bytes(path, stop)
    }

    #[inline]
    fn disk_cache(&self) -> Option<PathBuf> {
        rc::current().bazel_disk_cache.clone()
    }

    #[inline]
    fn disk_space(&self, path: &Path) -> Option<DiskSpace> {
        dx_process::disk_space(path)
    }

    #[inline]
    fn install_roots(&self, servers: &[Server]) -> Vec<PathBuf> {
        install_roots(self.config_output_roots(), servers)
    }

    #[inline]
    fn interrupted(&self) -> Option<i32> {
        dx_process_core::interrupted()
    }

    #[inline]
    fn max_slots(&self) -> usize {
        env::var(dx_env_vars::WORKTREE_MAX_SLOTS)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(DEFAULT_MAX_SLOTS)
    }

    #[inline]
    fn memory_available(&self) -> Option<u64> {
        slot_pool::memory_available()
    }

    #[inline]
    fn memory_total(&self) -> Option<u64> {
        slot_pool::available_memory()
    }

    #[inline]
    fn move_tree(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    #[inline]
    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs())
    }

    #[inline]
    fn output_roots(&self, servers: &[Server]) -> Vec<PathBuf> {
        let mut roots = self.install_roots(servers);
        if let Some(cache) = rc::user_cache_dir(&|name| env::var(name).ok()) {
            let file = cache.join("dx").join(ROOTS_FILE);
            let nested = rc::current().nested_shared.as_deref();
            for root in remember_roots(&file, &roots, servers, nested) {
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        roots
    }

    #[inline]
    fn process_alive(&self, pid: u32) -> bool {
        procs::pid_alive(pid)
    }

    #[inline]
    fn process_hidden(&self, pid: u32) -> bool {
        procs::hidden(pid)
    }

    #[inline]
    fn process_start(&self, pid: u32) -> Option<String> {
        procs::start_time(pid)
    }

    #[inline]
    fn processes(&self) -> Processes {
        scan()
    }

    #[inline]
    fn remove_tree(&self, path: &Path) -> io::Result<()> {
        dx_process::remove_tree(path)
    }

    #[inline]
    fn server_footprint(&self, server: &Server) -> u64 {
        server
            .rss_bytes
            .saturating_add(swap_bytes(server.pid))
            .saturating_add(descendant_bytes(Path::new("/proc"), server.pid))
    }

    #[inline]
    fn server_idle(&self, server: &Server) -> Option<bool> {
        output_base_idle(server.output_base.as_deref()?)
    }

    #[inline]
    fn server_last_used(&self, server: &Server) -> Option<u64> {
        output_base_used(server.output_base.as_deref()?)
    }

    #[inline]
    fn servers(&self) -> Vec<Server> {
        self.servers_checked().unwrap_or_default()
    }

    #[inline]
    fn servers_checked(&self) -> Option<Vec<Server>> {
        #[cfg(unix)]
        {
            list_servers().map(|text| parse_servers(&text))
        }
        #[cfg(windows)]
        {
            let infos = procs::command_lines().ok()?;
            Some(
                infos
                    .into_iter()
                    .filter_map(|info| {
                        server_from(info.pid, info.rss_bytes, &info.command_line, Os::host())
                    })
                    .collect(),
            )
        }
    }

    #[inline]
    fn servers_known(&self) -> bool {
        self.servers_checked().is_some()
    }

    #[inline]
    fn shutdown_server(&self, server: &Server) -> bool {
        let Some(bazel) = find_bazel() else {
            return false;
        };
        let Some(argv) = shutdown_argv(&bazel, rc::current().startup_opts(), server) else {
            return false;
        };
        let cwd = server
            .workspace
            .clone()
            .filter(|dir| dir.is_dir())
            .or_else(|| server.output_user_root.clone())
            .unwrap_or_else(|| PathBuf::from("/"));
        let spec = SpawnSpec::new(
            argv,
            CapturePolicy::new(1 << 16i32),
            cwd,
            Descendants::Detachable,
            EnvPolicy::Inherited { extra: Vec::new() },
            SHUTDOWN_TIMEOUT,
        );
        let stop: &dyn Fn() -> Option<i32> = &dx_process_core::interrupted;
        drop(run_within_until(&spec, CleanupBudget::STANDARD, stop));
        if stop().is_some() {
            return !self.process_alive(server.pid);
        }
        exit::wait_gone(server.pid, EXIT_WAIT).unwrap_or(false)
    }

    #[inline]
    fn repository_caches(&self, workspaces: &[PathBuf]) -> Vec<PathBuf> {
        let env_get = |name: &str| env::var(name).ok();
        let mut caches: Vec<PathBuf> = Vec::new();
        for workspace in workspaces {
            let named = rc::repository_caches(
                &env_get,
                workspace,
                &|path| path_io::read_to_string(path).ok(),
                true,
                &[],
                Os::host(),
            );
            for cache in named {
                if !caches.contains(&cache) {
                    caches.push(cache);
                }
            }
        }
        match rc::user_cache_dir(&env_get) {
            Some(dir) => remember_dirs(&dir.join("dx").join(REPOSITORY_CACHES_FILE), &caches),
            None => caches,
        }
    }

    #[inline]
    fn slot_rc(&self, checkout: &Path) -> Vec<String> {
        slot_rc_in(&|name| env::var(name).ok(), checkout)
    }

    #[inline]
    fn unseen_servers(&self) -> UnseenServers {
        unseen_servers(Os::host(), sees_host_processes())
    }
}

pub(super) fn slot_rc_in(env_get: &dyn Fn(&str) -> Option<String>, checkout: &Path) -> Vec<String> {
    let own = checkout.join(USER_BAZELRC);
    // Why: read with its own settings in place, the policy would leave them all out as already made.
    let read = |path: &Path| {
        let text = rc::read_file(path)?;
        if path == own {
            without_slot_block(path, &text).ok()
        } else {
            Some(text)
        }
    };
    let lane = slot_pool::worktree_lane(env_get);
    rc::BazelRcPolicy::from_env_in(env_get, checkout, &read, Some(lane)).slot_rc()
}
