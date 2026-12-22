use crate::shared;
use crate::signal;
use core::time::Duration;
use dx_os_sys::exit::Running;
use dx_path::host::Os;
#[cfg(unix)]
use dx_process_core::procs;
use std::fs;
use std::io;
use std::path::Path;
use std::process;
use std::time::Instant;

pub(crate) struct Processes {
    table: Vec<(u32, String)>,
}

impl Processes {
    pub(crate) fn command_line(&self, pid: u32) -> Option<String> {
        self.table
            .iter()
            .find(|entry| entry.0 == pid)
            .map(|entry| entry.1.clone())
    }

    pub(crate) fn pids(&self) -> Vec<u32> {
        self.table.iter().map(|&(pid, _)| pid).collect()
    }
    #[cfg(unix)]
    pub(crate) fn snapshot() -> Self {
        Self {
            table: procs::command_line_table(),
        }
    }

    #[cfg(windows)]
    pub(crate) fn snapshot() -> Self {
        Self {
            table: dx_process_core::procs::command_lines()
                .unwrap_or_default()
                .into_iter()
                .map(|info| (info.pid, info.command_line))
                .collect(),
        }
    }
}

#[must_use]
#[inline]
pub fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    return signal::alive(pid);
    #[cfg(not(windows))]
    alive_unix(pid)
}

#[cfg(not(windows))]
fn alive_unix(pid: u32) -> bool {
    signal::alive(pid) && !procs::zombie(pid)
}

pub(crate) fn normalized(os: Os, text: &str) -> String {
    let slashed_text = dx_path::without_verbatim_in(&text.replace('\\', "/"));
    match os {
        Os::Windows => slashed_text.to_lowercase(),
        _ => slashed_text,
    }
}

pub(crate) fn names_dir(os: Os, cmdline: &str, flag: &str, dir: &str) -> bool {
    let line = normalized(os, cmdline);
    let normal_dir = normalized(os, dir);
    let trimmed = normal_dir.trim_end_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    let needle = format!("{flag}{trimmed}");
    let mut from = 0;
    while let Some(found) = line.get(from..).and_then(|rest| rest.find(&needle)) {
        let at = from.saturating_add(found);
        let step = needle.chars().next().map_or(1, char::len_utf8);
        let Some((head, tail)) = line.split_at_checked(at) else {
            return false;
        };
        let Some(rest) = tail.strip_prefix(needle.as_str()) else {
            return false;
        };
        let before = head.chars().next_back();
        let after = rest.chars().next();
        let starts =
            flag.is_empty() || before.is_none_or(|ch| matches!(ch, ' ' | '"' | '\0' | '\t'));
        let ends = after.is_none_or(|ch| matches!(ch, '/' | '"' | ' ' | '\0' | '\t'));
        if starts && ends {
            return true;
        }
        from = at.saturating_add(step);
    }
    false
}

fn owned_in(processes: &Processes, pid: u32, user_root: &Path) -> bool {
    processes
        .command_line(pid)
        .is_some_and(|line| names_dir(Os::host(), &line, "", &user_root.to_string_lossy()))
}

#[cfg(unix)]
pub(crate) fn owned_by(pid: u32, user_root: &Path) -> bool {
    owned_in(&Processes::snapshot(), pid, user_root)
}

#[must_use]
#[inline]
pub fn servers(user_root: &Path) -> Vec<u32> {
    servers_from(&Processes::snapshot(), user_root)
}

fn servers_from(processes: &Processes, user_root: &Path) -> Vec<u32> {
    let Ok(entries) = fs::read_dir(user_root) else {
        return Vec::new();
    };
    let mut pids: Vec<u32> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| fs::read_to_string(entry.path().join("server/server.pid.txt")).ok())
        .filter_map(|text| text.trim().parse::<u32>().ok())
        .filter(|pid| alive(*pid) && owned_in(processes, *pid, user_root))
        .collect();
    pids.sort_unstable();
    pids
}

#[derive(Debug)]
pub(crate) struct Watched {
    pid: u32,
    running: Option<Running>,
}

pub(crate) fn watch(pids: Vec<u32>) -> Vec<Watched> {
    pids.into_iter()
        .filter_map(|pid| watched(pid, Running::open(pid)))
        .collect()
}

fn watched(pid: u32, running: io::Result<Option<Running>>) -> Option<Watched> {
    let running = match running {
        Ok(running) => Some(running?),
        Err(error) => {
            shared::warn(&format!("nested bazel: cannot watch server {pid}: {error}"));
            None
        }
    };
    Some(Watched { pid, running })
}

fn still_running(servers: Vec<Watched>, limit: Duration) -> Vec<Watched> {
    let deadline = Instant::now()
        .checked_add(limit)
        .unwrap_or_else(Instant::now);
    servers
        .into_iter()
        .filter_map(|server| match server.running {
            Some(running) => {
                let left = deadline.saturating_duration_since(Instant::now());
                watched(server.pid, running.wait(left))
            }
            None => Some(server),
        })
        .collect()
}

pub(crate) fn end(servers: Vec<Watched>) -> Vec<u32> {
    let mut left = still_running(servers, Duration::ZERO);
    for signal in [signal::SIGTERM, signal::SIGKILL] {
        for server in &left {
            let _sent = signal::send(server.pid, signal);
        }
        left = still_running(left, Duration::from_secs(5));
    }
    left.into_iter().map(|server| server.pid).collect()
}

fn workspace_prefixes(workspaces: &Path) -> Vec<String> {
    let mut prefixes = vec![workspaces.to_string_lossy().into_owned()];
    if let Ok(real) = fs::canonicalize(workspaces) {
        prefixes.push(real.to_string_lossy().into_owned());
    }
    prefixes
}

fn in_workspaces(cmdline: &str, prefixes: &[String]) -> bool {
    prefixes
        .iter()
        .any(|prefix| names_dir(Os::host(), cmdline, "--workspace_directory=", prefix))
}

#[must_use]
#[inline]
pub fn servers_in_workspaces(workspaces: &Path) -> Vec<u32> {
    servers_in_workspaces_from(&Processes::snapshot(), workspaces)
}

pub(crate) fn servers_in_workspaces_from(processes: &Processes, workspaces: &Path) -> Vec<u32> {
    let prefixes = workspace_prefixes(workspaces);
    let own = process::id();
    let mut pids: Vec<u32> = processes
        .pids()
        .into_iter()
        .filter(|pid| *pid != own && alive(*pid))
        .filter(|pid| {
            processes
                .command_line(*pid)
                .is_some_and(|line| in_workspaces(&line, &prefixes))
        })
        .collect();
    pids.sort_unstable();
    pids
}

pub(crate) fn slot_servers(user_root: &Path, workspaces: &Path) -> Vec<u32> {
    let processes = Processes::snapshot();
    let mut pids = servers_from(&processes, user_root);
    pids.extend(servers_in_workspaces_from(&processes, workspaces));
    pids.sort_unstable();
    pids.dedup();
    pids
}

fn slot_owns(cmdline: &str, user_root: &Path, workspaces: &Path) -> bool {
    names_dir(Os::host(), cmdline, "", &user_root.to_string_lossy())
        || in_workspaces(cmdline, &workspace_prefixes(workspaces))
}

pub(crate) fn kill_slot_servers(user_root: &Path, workspaces: &Path) -> Vec<u32> {
    kill_pids(slot_servers(user_root, workspaces), &|line| {
        slot_owns(line, user_root, workspaces)
    })
}

#[must_use]
#[inline]
pub fn kill_servers_in_workspaces(workspaces: &Path) -> Vec<u32> {
    let prefixes = workspace_prefixes(workspaces);
    kill_pids(servers_in_workspaces(workspaces), &|line| {
        in_workspaces(line, &prefixes)
    })
}

pub(crate) const fn rechecks_command_line(os: Os) -> bool {
    matches!(os, Os::Windows)
}

fn kill_pids(mut pids: Vec<u32>, still_ours: &dyn Fn(&str) -> bool) -> Vec<u32> {
    pids.sort_unstable();
    pids.dedup();
    let mut servers = watch(pids);
    if !servers.is_empty() && rechecks_command_line(Os::host()) {
        let processes = Processes::snapshot();
        servers.retain(|server| {
            processes
                .command_line(server.pid)
                .is_some_and(|line| still_ours(&line))
        });
    }
    end(servers)
}
