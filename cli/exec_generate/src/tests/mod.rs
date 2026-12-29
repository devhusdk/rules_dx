use super::wiring::manifest_of;
use super::*;
use crate::test_support::Harness;
use alloc::collections::BTreeSet;
use core::cell::RefCell;
use core::fmt::Write as _;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::preflight::RULES_DX_DEPS;
use dx_adopt::user_patches;
use dx_cli_testing::{
    FakeRunner, bazel_argv, change_effects, dx_notes, event, event_codes, events_of_kind,
    finished_event, generated_files, intended_create, intended_ignored, intended_modify,
    intended_witness, intended_witness_failed, intended_witness_with_result, invocation,
    json_events, plan_summaries, refused_change, settled_witness, stderr_diagnostics,
    without_bep_file,
};
use dx_plan::resolve::QueryResult;
use dx_testing::cli;
use dx_update::backend;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io;

fn proxy() -> (String, String) {
    (
        "HTTPS_PROXY".to_owned(),
        "http://proxy.invalid:3128".to_owned(),
    )
}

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
            let deps = dx_adopt::module_deps(self.workspace)
                .map_err(|error| io::Error::other(error.to_string()))?;
            self.seen.borrow_mut().push(deps);
        }
        self.inner.run(argv, cwd, env)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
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
        finished_event(&self.0)
    }

    fn changes(&self) -> Vec<&serde_json::Value> {
        events_of_kind(&self.0, "change")
    }

    fn codes(&self) -> Vec<&str> {
        event_codes(&self.0)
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

fn pin_uv(harness: &mut Harness) {
    for var in [dx_env_vars::UV_BIN, dx_env_vars::UV_PYTHON] {
        let path = dx_process::PinnedVar::Path(harness.workspace.join(var));
        let _previous = harness.pinned_tools.insert(var.to_owned(), path);
    }
    harness.tool_version = Some(backend::UV_VERSION_LINE.to_owned());
}

mod differential;
mod exit_and_witness;
mod host_inputs;
mod lock_resolvers;
mod lock_wiring;
mod settles;
mod targets;
mod wheel_imports;
