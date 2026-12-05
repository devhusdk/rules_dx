use std::path::PathBuf;

use super::host::{Host, Server, same_path};

/// The `BUDGET_SECS` constant.
pub const BUDGET_SECS: u64 = 20;

/// The `Keep` struct.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Keep {
    /// The `roots` field.
    pub roots: Vec<PathBuf>,
    /// The `workspaces` field.
    pub workspaces: Vec<PathBuf>,
}

/// The `Reaped` struct.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Reaped {
    /// The `bytes` field.
    pub bytes: u64,
    /// The `servers` field.
    pub servers: usize,
}

impl Keep {
    fn allows(&self, server: &Server) -> bool {
        let (Some(workspace), Some(_), Some(root)) = (
            server.workspace.as_deref(),
            server.output_base.as_deref(),
            server.output_user_root.as_deref(),
        ) else {
            return false;
        };
        self.roots.iter().any(|keep| same_path(root, keep))
            && !self
                .workspaces
                .iter()
                .any(|keep| same_path(workspace, keep))
    }

    /// The `new` function.
    #[must_use]
    #[inline]
    pub const fn new(roots: Vec<PathBuf>, workspaces: Vec<PathBuf>) -> Self {
        Self { roots, workspaces }
    }
}

/// The `reap_idle` function.
#[inline]
pub fn idle(host: &dyn Host, keep: &Keep, target: u64, min_idle: u64) -> Reaped {
    let start = host.now();
    let mut candidates: Vec<(u64, Server)> = host
        .servers()
        .into_iter()
        .filter(|server| keep.allows(server))
        .filter_map(|server| {
            let used = host.server_last_used(&server)?;
            (start.saturating_sub(used) >= min_idle && host.server_idle(&server) == Some(true))
                .then_some((used, server))
        })
        .collect();
    candidates.sort_by_key(|candidate| (candidate.0, candidate.1.pid));
    let mut reaped = Reaped::default();
    for (_, server) in candidates {
        if reaped.bytes >= target
            || host.interrupted().is_some()
            || host.now().saturating_sub(start) >= BUDGET_SECS
        {
            break;
        }
        if host.server_idle(&server) != Some(true) {
            continue;
        }
        let bytes = host.server_footprint(&server);
        if host.shutdown_server(&server) {
            reaped.servers = reaped.servers.saturating_add(1);
            reaped.bytes = reaped.bytes.saturating_add(bytes);
        }
    }
    reaped
}
