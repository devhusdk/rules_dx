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

struct Stream(Vec<serde_json::Value>);

impl Stream {
    #[track_caller]
    fn of(out: &str) -> Self {
        Self(json_events(out))
    }

    #[track_caller]
    fn started(&self) -> &serde_json::Value {
        event(&self.0, "command_started")
    }

    #[track_caller]
    fn finished(&self) -> &serde_json::Value {
        let last = self.0.last().expect("an event");
        assert_eq!(last["event"], "command_finished", "{:?}", self.0);
        last
    }

    fn changes(&self) -> Vec<&serde_json::Value> {
        events_of_kind(&self.0, "change")
    }

    fn codes(&self) -> Vec<&str> {
        self.0
            .iter()
            .filter_map(|event| event["code"].as_str())
            .collect()
    }

    #[track_caller]
    fn with_code(&self, code: &str) -> &serde_json::Value {
        self.0
            .iter()
            .find(|event| event["code"] == code)
            .unwrap_or_else(|| panic!("no {code} event in {:?}", self.0))
    }
}

#[track_caller]
fn module_of(harness: &Harness) -> dx_module_bazel::ModuleFile {
    let text = fs::read_to_string(harness.workspace.join("MODULE.bazel")).expect("read");
    dx_module_bazel::ModuleFile::parse(&text).unwrap_or_else(|err| panic!("{err}: {text}"))
}

mod differential;
mod exit_and_witness;
mod lock_resolvers;
mod lock_wiring;
