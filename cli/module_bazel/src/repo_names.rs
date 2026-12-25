use alloc::collections::BTreeMap;

use crate::types::{Call, ModuleError, Value};
use crate::{ModuleFile, RULES_DX};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct RepoNames {
    known: BTreeMap<String, String>,
    unnamed: Option<ModuleError>,
    unreadable: Option<ModuleError>,
}

enum Named<'call> {
    Hidden,
    Repo(&'call str),
    Unreadable(ModuleError),
}

fn read<'call>(call: &'call Call, name: &str) -> Named<'call> {
    let line = call.line;
    let computed = || {
        Named::Unreadable(ModuleError::ComputedRepoName {
            line,
            name: name.to_owned(),
        })
    };
    match call.arg("repo_name") {
        None if call.unpacked => computed(),
        None => call.str("name").map_or(Named::Hidden, Named::Repo),
        Some(value) => match *value {
            Value::Str(ref literal) if literal.value.is_empty() => {
                call.str("name").map_or(Named::Hidden, Named::Repo)
            }
            Value::Str(ref literal) if valid_repo_name(&literal.value) => {
                Named::Repo(&literal.value)
            }
            Value::Str(ref literal) => Named::Unreadable(ModuleError::InvalidRepoName {
                line,
                name: name.to_owned(),
                repo: literal.value.clone(),
            }),
            Value::Ident(ref word) if word == "None" => Named::Hidden,
            Value::Computed { .. }
            | Value::Dict(_)
            | Value::Ident(_)
            | Value::Int(_)
            | Value::List(_) => computed(),
        },
    }
}

fn valid_repo_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

impl RepoNames {
    pub(crate) fn of(calls: &[Call]) -> Self {
        let mut names = Self::default();
        for call in calls {
            if !matches!(call.name.as_str(), "bazel_dep" | "module") {
                continue;
            }
            let Some(name) = call.str("name") else {
                if call.name == "bazel_dep" {
                    let _first = names
                        .unnamed
                        .get_or_insert(ModuleError::ComputedName { line: call.line });
                }
                continue;
            };
            match read(call, name) {
                Named::Hidden if name == RULES_DX => {
                    let _first = names
                        .unnamed
                        .get_or_insert_with(|| ModuleError::HiddenRepo {
                            line: call.line,
                            name: name.to_owned(),
                        });
                }
                Named::Hidden => {}
                Named::Repo(repo) => {
                    let _first = names
                        .known
                        .entry(name.to_owned())
                        .or_insert_with(|| repo.to_owned());
                }
                Named::Unreadable(error) => {
                    let _first = names.unreadable.get_or_insert(error);
                }
            }
        }
        names
    }

    pub(crate) fn get(&self, module: &str) -> Option<&str> {
        self.known.get(module).map(String::as_str)
    }

    pub(crate) const fn unreadable(&self) -> Option<&ModuleError> {
        self.unreadable.as_ref()
    }

    pub(crate) fn share(files: &mut [(Option<String>, ModuleFile)]) {
        let mut known = BTreeMap::new();
        for entry in &*files {
            for (module, repo) in &entry.1.repos.known {
                let _first = known.entry(module.clone()).or_insert_with(|| repo.clone());
            }
        }
        for entry in files {
            entry.1.repos.known.clone_from(&known);
        }
    }
}

#[inline]
pub fn rules_dx_repo_in<'file>(
    files: impl IntoIterator<Item = &'file ModuleFile>,
) -> Result<&'file str, ModuleError> {
    let mut problem = None;
    for file in files {
        if let Some(repo) = file.repos.get(RULES_DX) {
            return Ok(repo);
        }
        problem = problem.or_else(|| {
            file.repos
                .unreadable
                .as_ref()
                .or(file.repos.unnamed.as_ref())
        });
    }
    problem.map_or(Ok(RULES_DX), |error| Err(error.clone()))
}
