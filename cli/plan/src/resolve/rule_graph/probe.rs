use super::offline::OFFLINE_FLAG;
use super::unloaded::LoadErrors;
use crate::resolve::exclude::covered;
use crate::resolve::query::{query_file_option, write_query_file};
use crate::resolve::{QueryFailure, QueryRunner, ResolveError, ResolvedScope, quote_set};
use dx_adopt::{SourceTree, packages_in};
use dx_process::SettinglessVerb;
use std::path::Path;

pub(super) struct Probe<'run> {
    pub(super) runner: &'run dyn QueryRunner,
    pub(super) startup_options: &'run [String],
    pub(super) workspace: &'run Path,
}

impl Probe<'_> {
    pub(super) fn attribute(
        &self,
        errors: &mut LoadErrors,
        scope: &ResolvedScope,
    ) -> Result<(), ResolveError> {
        if errors.scope_downloads.is_empty() || scope.excluded.is_empty() {
            return Ok(());
        }
        let packages = packages_in(&SourceTree::settled(self.workspace), &scope.excluded)
            .map_err(ResolveError::Config)?;
        let wildcards: Vec<String> = packages
            .iter()
            .map(|package| format!("//{package}:all"))
            .collect();
        let excluded = self.load_errors(&wildcards, None)?;
        if excluded.broken.is_empty() {
            return Ok(());
        }
        for (package, downloads) in excluded.broken {
            errors.broken.entry(package).or_default().extend(downloads);
        }
        let others: Vec<String> = scope
            .targets
            .iter()
            .filter(|target| !covered(&scope.excluded, target))
            .cloned()
            .collect();
        let blocked: Vec<&str> = errors
            .broken
            .iter()
            .filter(|entry| !entry.1.is_empty())
            .map(|entry| entry.0.as_str())
            .collect();
        let deleted = format!("--deleted_packages={}", blocked.join(","));
        let rest = self.load_errors(&others, Some(deleted))?;
        let is_same_break = rest
            .broken
            .keys()
            .all(|package| errors.broken.contains_key(package));
        if is_same_break && !rest.is_unexplained {
            errors.scope_downloads = rest.scope_downloads;
        }
        Ok(())
    }

    fn load_errors(
        &self,
        targets: &[String],
        option: Option<String>,
    ) -> Result<LoadErrors, ResolveError> {
        if targets.is_empty() {
            return Ok(LoadErrors::default());
        }
        let expression = format!("set({})", quote_set(targets));
        let file = write_query_file(&expression, &expression)?;
        let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, self.startup_options);
        argv.extend(["--keep_going", OFFLINE_FLAG].map(str::to_owned));
        argv.extend(option);
        argv.push(query_file_option(&file));
        let result = self
            .runner
            .run_query(&argv, self.workspace)
            .map_err(|error| ResolveError::query(&expression, QueryFailure::launch(&error)))?;
        Ok(if result.code == Some(0) {
            LoadErrors::default()
        } else {
            LoadErrors::read(self.workspace, &result.stderr)
        })
    }
}
