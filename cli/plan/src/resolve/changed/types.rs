use std::sync::OnceLock;

use alloc::collections::{BTreeMap, BTreeSet};

use crate::resolve::RuleGraph;
use crate::resolve::extension_scope::Scope;

pub(super) const ROOT_MODULE: &str = "MODULE.bazel";

pub(super) const ROOT_LOCK: &str = "MODULE.bazel.lock";

pub(super) const SHOWN_REPOS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidenedScope {
    pub reason: String,
    pub repos: Vec<String>,
    pub scope: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AspectWidening {
    pub aspects: BTreeSet<String>,
    pub reason: String,
}

#[derive(Debug)]
pub struct AffectedSelection {
    pub aspect_widened: Vec<AspectWidening>,
    pub graph: Option<RuleGraph>,
    pub targets: Vec<String>,
    pub widened: Vec<WidenedScope>,
}

pub(super) struct ModuleEdit {
    pub(super) loads: Vec<String>,
    pub(super) modules: BTreeSet<String>,
    pub(super) path: String,
    pub(super) scopes: BTreeSet<Scope>,
}

pub(super) type ModuleFiles = (Vec<Option<String>>, Vec<dx_module_bazel::ModuleFile>);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Fallback {
    Keep,
    Package { scope: String, reason: String },
}

pub(super) type Extensions = BTreeMap<String, BTreeSet<String>>;

pub(super) type Implicit = OnceLock<Result<dx_adopt::ImplicitDependencies, dx_error::DxError>>;
