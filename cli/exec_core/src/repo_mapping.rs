use alloc::collections::BTreeMap;
use dx_module_bazel::RepoImport;
use dx_plan::resolve::{QueryFailure, QueryRunner, ResolveError};
use dx_process::SettinglessVerb;
use std::path::Path;

const VERB: &str = "dump_repo_mapping";

const MAIN_REPOSITORY: &str = "";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RepoMapping(BTreeMap<String, String>);

impl RepoMapping {
    #[inline]
    pub fn read(
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Result<Self, ResolveError> {
        let mut argv = dx_process::settingless_argv(SettinglessVerb::Mod, startup_options);
        argv.extend([VERB, MAIN_REPOSITORY].map(str::to_owned));
        let result = ResolveError::run(runner, &argv, workspace, VERB)?;
        serde_json::from_slice(&result.stdout)
            .map(Self)
            .map_err(|error| Self::unreadable(error.to_string()))
    }

    pub(crate) fn unreadable(detail: String) -> ResolveError {
        ResolveError::query(VERB, QueryFailure::Output { detail })
    }

    #[inline]
    #[must_use]
    pub fn canonical(&self, apparent: &str) -> Option<&str> {
        self.0.get(apparent).map(String::as_str)
    }

    #[inline]
    #[must_use]
    pub fn extension_prefix(&self, import: &RepoImport) -> Option<&str> {
        self.canonical(&import.alias)?
            .strip_suffix(&import.repo)
            .filter(|prefix| prefix.ends_with('+'))
    }

    #[inline]
    #[must_use]
    pub fn inverted(self) -> BTreeMap<String, String> {
        let mut inverted = BTreeMap::new();
        for (apparent, canonical) in self.0 {
            if !apparent.is_empty() && !canonical.is_empty() {
                let _first = inverted.entry(canonical).or_insert(apparent);
            }
        }
        inverted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverting_names_each_repository_once_and_skips_the_main_one() {
        let mapping: BTreeMap<String, String> = [
            ("", ""),
            ("a", "x+"),
            ("b", "x+"),
            ("rules_dx", ""),
            ("y", "+ext+y"),
        ]
        .into_iter()
        .map(|(apparent, canonical)| (apparent.to_owned(), canonical.to_owned()))
        .collect();
        let inverted = RepoMapping(mapping).inverted();
        let pairs: Vec<(&str, &str)> = inverted
            .iter()
            .map(|(canonical, apparent)| (canonical.as_str(), apparent.as_str()))
            .collect();
        assert_eq!(pairs, [("+ext+y", "y"), ("x+", "a")]);
    }
}
