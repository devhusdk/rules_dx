use core::cell::OnceCell;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use dx_baseline_store::{Key, KeyParts, Store, inherited_env};
use dx_error::DxError;
use dx_module_bazel::ModuleFile;
use dx_plan::args::Invocation;
use dx_plan::resolve::{BaselineStore, LocalBaselineStore};

#[derive(Debug)]
pub(super) struct Baselines {
    local: LocalBaselineStore,
    env_options: Vec<String>,
    options: Vec<String>,
    publish: bool,
    remote: OnceCell<Result<Option<Store>, String>>,
    workspace: PathBuf,
    workspace_facts: OnceCell<WorkspaceFacts>,
}

#[derive(Debug)]
struct WorkspaceFacts {
    bazel_version: String,
    module_name: String,
}

pub(super) struct Loaded {
    pub(super) blob: Vec<u8>,
    pub(super) local: bool,
}

fn remote_error(error: impl core::fmt::Display) -> DxError {
    DxError::infra(format!("remote baseline: {error}"))
}

pub(super) const BAZEL_VERSION_ENV: &str = "USE_BAZEL_VERSION";

fn bazel_version(workspace: &Path) -> String {
    env::var(BAZEL_VERSION_ENV)
        .ok()
        .filter(|version| !version.trim().is_empty())
        .or_else(|| fs::read_to_string(workspace.join(".bazelversion")).ok())
        .map(|version| version.trim().to_owned())
        .unwrap_or_default()
}

pub(super) fn publishes(get: &dyn Fn(&str) -> Option<String>) -> bool {
    get("DX_BASELINE_PUBLISH").is_none_or(|value| value.trim() != "false")
}

fn module_name(workspace: &Path) -> String {
    fs::read_to_string(workspace.join("MODULE.bazel"))
        .ok()
        .and_then(|text| {
            let file = ModuleFile::parse(&text).ok()?;
            let name = file.calls_named("module").next()?.str("name")?.to_owned();
            Some(name)
        })
        .unwrap_or_default()
}

impl Baselines {
    pub(super) fn new(workspace: &Path, invocation: &Invocation) -> Self {
        Self {
            local: LocalBaselineStore::new(workspace),
            env_options: dx_process::rc::current()
                .command_options(super::env_verb(invocation), &invocation.bazel_options),
            options: dx_process::rc::current().command_options(
                super::rc_verb(invocation.command),
                &invocation.bazel_options,
            ),
            publish: publishes(&|name| env::var(name).ok()),
            remote: OnceCell::new(),
            workspace: workspace.to_path_buf(),
            workspace_facts: OnceCell::new(),
        }
    }

    fn remote(&self) -> Result<Option<&Store>, DxError> {
        self.remote
            .get_or_init(|| {
                Store::open(&self.options, &self.workspace).map_err(|error| error.to_string())
            })
            .as_ref()
            .map(Option::as_ref)
            .map_err(remote_error)
    }

    pub(super) fn load_with_origin(&self, key: &str) -> Result<Option<Loaded>, DxError> {
        if let Some(blob) = self.local.load(key)? {
            return Ok(Some(Loaded { blob, local: true }));
        }
        let Some(store) = self.remote()? else {
            return Ok(None);
        };
        Ok(store
            .get(&self.key(key))
            .map_err(remote_error)?
            .map(|blob| Loaded { blob, local: false }))
    }

    pub(super) fn key(&self, baseline: &str) -> Key {
        let facts = self.workspace_facts.get_or_init(|| WorkspaceFacts {
            bazel_version: bazel_version(&self.workspace),
            module_name: module_name(&self.workspace),
        });
        let env = inherited_env(&self.env_options, &|name| env::var(name).ok());
        Key::new(&KeyParts {
            baseline,
            bazel_version: &facts.bazel_version,
            env: &env,
            options: &self.options,
            workspace: &facts.module_name,
        })
    }
}

impl BaselineStore for Baselines {
    fn load(&self, key: &str) -> Result<Option<Vec<u8>>, DxError> {
        Ok(self.load_with_origin(key)?.map(|loaded| loaded.blob))
    }

    fn save(&self, key: &str, blob: &[u8]) -> Result<(), DxError> {
        self.local.save(key, blob)?;
        if !self.publish {
            return Ok(());
        }
        match self.remote()? {
            Some(store) if !store.read_only() => {
                store.put(&self.key(key), blob).map_err(remote_error)
            }
            _ => Ok(()),
        }
    }
}
