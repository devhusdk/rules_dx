use core::cell::RefCell;
use std::sync::OnceLock;

use alloc::collections::{BTreeMap, BTreeSet};

use crate::resolve::{RuleGraph, Scopes};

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
    pub exact: BTreeSet<String>,
    pub graph: Option<RuleGraph>,
    pub targets: Vec<String>,
    pub widened: Vec<WidenedScope>,
}

impl AffectedSelection {
    #[must_use]
    #[inline]
    pub fn scopes(&self) -> Scopes<'_> {
        Scopes::new(&self.targets, &self.exact)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Fallback {
    Keep,
    Package { scope: String, reason: String },
}

pub(super) type Extensions = BTreeMap<String, BTreeSet<String>>;

pub(super) type Implicit = OnceLock<Result<dx_adopt::ImplicitDependencies, dx_error::DxError>>;

pub(super) type Toolchains = RefCell<BTreeMap<String, String>>;
