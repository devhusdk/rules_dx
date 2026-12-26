use super::direct_inputs::{UsedRepositoriesError, download_needed};
use super::unloaded::LoadErrors;
use crate::resolve::entry::resolve_named;
use crate::resolve::{QueryResult, QueryRunner, ResolveError, ResolvedScope};
use alloc::collections::BTreeSet;
use core::cell::RefCell;
use dx_adopt::SourceTree;
use dx_process::SettinglessVerb;
use std::io;
use std::path::Path;

pub(crate) const OFFLINE_FLAG: &str = "--repository_disable_download";

struct OfflineQuery<'runner> {
    downloads: RefCell<BTreeSet<String>>,
    inner: &'runner dyn QueryRunner,
}

impl QueryRunner for OfflineQuery<'_> {
    fn inner(&self) -> Option<&dyn QueryRunner> {
        Some(self.inner)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let verb = SettinglessVerb::Query.name();
        let mut offline = argv.to_vec();
        if let Some(at) = argv.iter().position(|arg| arg == verb) {
            offline.insert(at.saturating_add(1), OFFLINE_FLAG.to_owned());
        }
        let result = self.inner.run_query(&offline, cwd)?;
        let errors = LoadErrors::read(cwd, &result.stderr);
        let _earlier = self.downloads.replace(
            errors
                .broken
                .into_values()
                .flatten()
                .chain(errors.scope_downloads)
                .collect(),
        );
        Ok(result)
    }
}

#[inline]
pub fn resolve_offline(
    scopes: &[String],
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ResolvedScope, UsedRepositoriesError> {
    let offline = OfflineQuery {
        downloads: RefCell::default(),
        inner: runner,
    };
    resolve_named(scopes, tree, &offline, startup_options).map_err(|error| {
        let downloads = offline.downloads.take();
        if matches!(error, ResolveError::QueryFailed { .. }) && !downloads.is_empty() {
            download_needed(&downloads)
        } else {
            error.into()
        }
    })
}

#[cfg(test)]
#[path = "offline_tests.rs"]
mod tests;
