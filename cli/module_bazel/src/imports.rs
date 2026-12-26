use alloc::collections::BTreeMap;

use crate::parse::extension_arg;
use crate::types::{Call, Value};
use crate::{GAZELLE_MODULE, ModuleFile};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepoImport {
    pub alias: String,
    pub repo: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExtensionImports(BTreeMap<(String, String), Vec<RepoImport>>);

impl ExtensionImports {
    #[must_use]
    #[inline]
    pub fn of<'file>(files: impl IntoIterator<Item = &'file ModuleFile>) -> Self {
        let mut imports: BTreeMap<_, Vec<RepoImport>> = BTreeMap::new();
        for file in files {
            for call in file.calls_named("use_repo") {
                let Some(extension) = call
                    .positional
                    .first()
                    .and_then(Value::as_ident)
                    .and_then(|binding| file.bound_extension(binding, call.line))
                else {
                    continue;
                };
                imports
                    .entry(extension)
                    .or_default()
                    .extend(call.repo_imports().map(|(alias, repo)| RepoImport {
                        alias: alias.to_owned(),
                        repo: repo.to_owned(),
                    }));
            }
        }
        Self(imports)
    }

    #[must_use]
    #[inline]
    pub fn of_binding(&self, file: &ModuleFile, binding: &str, line: usize) -> &[RepoImport] {
        file.bound_extension(binding, line)
            .and_then(|extension| self.0.get(&extension))
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    #[inline]
    pub fn of_tag(&self, file: &ModuleFile, line: usize) -> &[RepoImport] {
        file.calls()
            .iter()
            .filter(|call| call.line == line)
            .find_map(|call| call.name.split_once('.'))
            .map_or(&[], |(binding, _)| self.of_binding(file, binding, line))
    }
}

impl Call {
    pub(crate) fn repo_imports(&self) -> impl Iterator<Item = (&str, &str)> {
        let same_name = self.positional.iter().skip(1).filter_map(|value| {
            let repo = value.as_str_literal()?.value.as_str();
            Some((repo, repo))
        });
        let renamed = self.named.iter().chain(&self.kwargs).filter_map(|entry| {
            let repo = entry.1.as_str_literal()?.value.as_str();
            Some((entry.0.as_str(), repo))
        });
        same_name.chain(renamed)
    }
}

impl ModuleFile {
    #[must_use]
    #[inline]
    pub fn go_and_maven_bindings(&self) -> Vec<(&str, usize)> {
        let gazelle = self.repo_name(GAZELLE_MODULE).unwrap_or(GAZELLE_MODULE);
        let mut found = self.extension_bindings(&format!("@{gazelle}//:extensions.bzl"), "go_deps");
        let maven = self.maven_proxies();
        found.extend(
            self.calls_named("use_extension")
                .filter_map(|call| Some((call.binding.as_deref()?, call.line)))
                .filter(|(binding, _)| maven.contains(binding)),
        );
        found
    }

    fn bound_extension(&self, binding: &str, line: usize) -> Option<(String, String)> {
        let call = self
            .calls_named("use_extension")
            .filter(|call| call.line <= line && call.binding.as_deref() == Some(binding))
            .last()?;
        Some((
            extension_arg(call, 0, "extension_bzl_file")?.to_owned(),
            extension_arg(call, 1, "extension_name")?.to_owned(),
        ))
    }
}
