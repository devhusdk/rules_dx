use alloc::collections::BTreeMap;

use crate::parse::extension_arg;
use crate::types::{Call, Value};
use crate::{APT_MODULE, GAZELLE_MODULE, ModuleFile};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepoImport {
    pub alias: String,
    pub repo: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExtensionImports(BTreeMap<Extension, Vec<RepoImport>>);

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Extension {
    bzl: String,
    isolated: Option<(String, String)>,
    name: String,
}

impl RepoImport {
    #[must_use]
    #[inline]
    pub fn unrenamed(repo: &str) -> Self {
        Self {
            alias: repo.to_owned(),
            repo: repo.to_owned(),
        }
    }

    pub(crate) fn render(&self) -> String {
        if self.alias == self.repo {
            format!("\"{}\"", self.repo)
        } else {
            format!("{} = \"{}\"", self.alias, self.repo)
        }
    }
}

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
    fn is_isolated(&self) -> bool {
        self.arg("isolate").and_then(Value::as_ident) == Some("True")
    }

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
    pub fn lock_extension_bindings(&self) -> Vec<(&str, usize)> {
        let gazelle = self.repo_name(GAZELLE_MODULE).unwrap_or(GAZELLE_MODULE);
        let mut found = self.extension_bindings(&format!("@{gazelle}//:extensions.bzl"), "go_deps");
        let apt = self.repo_name(APT_MODULE).unwrap_or(APT_MODULE);
        found.extend(self.extension_bindings(&format!("@{apt}//apt:extensions.bzl"), "apt"));
        let maven = self.maven_proxies();
        found.extend(
            self.calls_named("use_extension")
                .filter_map(|call| Some((call.binding.as_deref()?, call.line)))
                .filter(|(binding, _)| maven.contains(binding)),
        );
        found
    }

    fn bound_extension(&self, binding: &str, line: usize) -> Option<Extension> {
        let call = self.use_extension(binding, line)?;
        Some(Extension {
            bzl: extension_arg(call, 0, "extension_bzl_file")?.to_owned(),
            isolated: call
                .is_isolated()
                .then(|| (binding.to_owned(), self.source.clone())),
            name: extension_arg(call, 1, "extension_name")?.to_owned(),
        })
    }

    #[must_use]
    #[inline]
    pub fn is_isolated(&self, binding: &str, line: usize) -> bool {
        self.use_extension(binding, line)
            .is_some_and(Call::is_isolated)
    }

    pub(crate) fn isolated_binding<'file>(&self, tag: &'file Call) -> Option<&'file str> {
        let (binding, _) = tag.name.rsplit_once('.')?;
        self.is_isolated(binding, tag.line).then_some(binding)
    }

    #[must_use]
    #[inline]
    pub fn repo_imports(&self, binding: &str) -> Vec<RepoImport> {
        self.calls_named("use_repo")
            .filter(|call| call.positional.first().and_then(Value::as_ident) == Some(binding))
            .flat_map(Call::repo_imports)
            .map(|(alias, repo)| RepoImport {
                alias: alias.to_owned(),
                repo: repo.to_owned(),
            })
            .collect()
    }

    fn use_extension(&self, binding: &str, line: usize) -> Option<&Call> {
        self.calls_named("use_extension")
            .filter(|call| call.line <= line && call.binding.as_deref() == Some(binding))
            .last()
    }
}
