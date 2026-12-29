extern crate alloc;

mod reference;
mod resolve;
mod settings_table_gen {
    include!(env!("DX_SETTINGS_TABLE_GEN"));
}
mod table;
mod tags;
mod values;

#[cfg(test)]
mod settings_tests;

use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dx_error::{DxError, Location};
use dx_module_bazel::{
    LoadError, MODULE_BAZEL, label_path, load_with_includes_labeled, read_module,
};

use crate::settings_table_gen::{DEFAULTS, SUPPORTED};

pub use crate::reference::reference;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FamilySelection {
    pub format: Vec<String>,
    pub lint: Vec<String>,
    pub typecheck: Vec<String>,
}

impl FamilySelection {
    #[inline]
    #[must_use]
    pub const fn capabilities(&self) -> [(&'static str, &Vec<String>); 3] {
        [
            ("lint", &self.lint),
            ("format", &self.format),
            ("typecheck", &self.typecheck),
        ]
    }

    #[inline]
    pub fn tools(&self) -> impl Iterator<Item = &String> {
        self.capabilities().into_iter().flat_map(|(_, tools)| tools)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CoverageMinimums {
    pub min: Option<u32>,
    pub min_changed_lines: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Settings {
    pub allowed_large_files: Vec<String>,
    pub cache_key_header: Option<String>,
    pub conventional_commits: bool,
    pub coverage: CoverageMinimums,
    pub families: BTreeMap<String, FamilySelection>,
    pub generate_targets: Vec<String>,
    pub named: BTreeSet<String>,
}

pub(crate) fn choices<'name>(names: impl Iterator<Item = &'name str>) -> String {
    let names: Vec<String> = names.map(|name| format!("`{name}`")).collect();
    if names.is_empty() {
        return "leave the list empty".to_owned();
    }
    format!("choose from {}", names.join(", "))
}

#[inline]
#[must_use]
pub fn language_ids() -> BTreeSet<&'static str> {
    DEFAULTS.iter().chain(SUPPORTED).map(|row| row.id).collect()
}

fn load_with(
    text: &str,
    read_include: &dyn Fn(&str) -> Result<String, DxError>,
) -> Result<Settings, DxError> {
    let files = load_with_includes_labeled(text, read_include).map_err(|error| match error {
        LoadError::Parse(problem) | LoadError::Read(problem) => problem,
    })?;
    resolve::resolve(&tags::read(&files)?)
}

#[inline]
pub fn load(workspace: &Path) -> Result<Settings, DxError> {
    let read = |rel: &str| {
        read_module(&workspace.join(rel)).map_err(|error| {
            DxError::failure(error.to_string())
                .with_location(Some(Location::within(workspace, error.path())))
        })
    };
    load_with(&read(MODULE_BAZEL)?, &|label| {
        read(&label_path(label).map_err(DxError::failure)?)
    })
}

#[inline]
pub fn parse(module: &str) -> Result<Settings, DxError> {
    load_with(module, &|_| Ok(String::new()))
}
