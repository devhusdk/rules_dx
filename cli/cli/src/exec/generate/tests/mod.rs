use super::wiring::manifest_of;
use super::*;
use crate::exec::test_support::*;
use alloc::collections::BTreeSet;
use core::cell::RefCell;
use core::fmt::Write as _;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::preflight::RULES_DX_DEPS;
use dx_adopt::user_patches;
use dx_plan::resolve::QueryResult;
use dx_testing::cli;
use dx_update::backend;
use std::collections::HashMap;
use std::io;

struct ModuleAtRefresh<'a> {
    inner: FakeRunner,
    seen: RefCell<Vec<BTreeSet<String>>>,
    workspace: &'a Path,
}

impl dx_process::Runner for ModuleAtRefresh<'_> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        self.inner.pinned_tool(var)
    }

    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        if argv.iter().any(|arg| arg == "deps")
            && argv.iter().any(|arg| arg == "--lockfile_mode=update")
        {
            self.seen
                .borrow_mut()
                .push(dx_adopt::module_deps(self.workspace));
        }
        self.inner.run(argv, cwd, env)
    }
}

mod differential;
mod exit_and_witness;
mod lock_resolvers;
mod lock_wiring;
