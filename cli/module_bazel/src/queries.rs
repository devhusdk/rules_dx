use alloc::collections::BTreeSet;

use crate::includes::label_path;
use crate::parse::{extension_arg, required};
use crate::types::{Call, ModuleError, Str, Value};
use crate::{DART_MODULE, JS_MODULE, ModuleFile, PY_MODULE, RS_MODULE, RUBY_MODULE};

fn collect_strings<'value>(value: &'value Value, found: &mut Vec<&'value str>) {
    match *value {
        Value::Dict(ref entries) => {
            for entry in entries {
                collect_strings(&entry.0, found);
                collect_strings(&entry.1, found);
            }
        }
        Value::List(ref items) => {
            for item in items {
                collect_strings(item, found);
            }
        }
        Value::Str(ref literal) => found.push(&literal.value),
        Value::Computed { .. } | Value::Ident(_) | Value::Int(_) => {}
    }
}

fn main_repo_path(text: &str, own: Option<&str>) -> Option<String> {
    let label = if let Some(named) = text.strip_prefix('@') {
        let (repo, rest) = named.split_once("//")?;
        if !matches!(repo, "" | "@") && Some(repo) != own {
            return None;
        }
        format!("//{rest}")
    } else if text.starts_with("//") {
        text.to_owned()
    } else {
        format!("//:{}", text.strip_prefix(':').unwrap_or(text))
    };
    label_path(&label).ok()
}

fn is_marked_label(text: &str) -> bool {
    text.starts_with(['@', '/', ':'])
}

impl ModuleFile {
    #[inline]
    pub fn bazel_dep(&self, name: &str) -> Result<&Call, ModuleError> {
        let mut found = Vec::new();
        for call in self.calls_named("bazel_dep") {
            match call.arg("name").and_then(Value::as_str_literal) {
                Some(literal) => {
                    if literal.value == name {
                        found.push(call);
                    }
                }
                None => return Err(ModuleError::ComputedName { line: call.line }),
            }
        }
        match found.as_slice() {
            &[] => Err(ModuleError::NotFound {
                name: name.to_owned(),
            }),
            &[call] => Ok(call),
            many => Err(ModuleError::Ambiguous {
                count: many.len(),
                name: name.to_owned(),
            }),
        }
    }

    #[inline]
    pub fn bazel_dep_version(&self, name: &str) -> Result<&Str, ModuleError> {
        let call = self.bazel_dep(name)?;
        match call.arg("version").map(Value::as_str_literal) {
            Some(Some(literal)) => Ok(literal),
            Some(None) => Err(ModuleError::ComputedVersion {
                line: call.line,
                name: name.to_owned(),
            }),
            None if call.unpacked => Err(ModuleError::ComputedVersion {
                line: call.line,
                name: name.to_owned(),
            }),
            None => Err(ModuleError::MissingVersion {
                line: call.line,
                name: name.to_owned(),
            }),
        }
    }

    #[must_use]
    #[inline]
    pub fn calls(&self) -> &[Call] {
        &self.calls
    }

    #[inline]
    pub fn calls_named<'life_a>(
        &'life_a self,
        name: &'life_a str,
    ) -> impl Iterator<Item = &'life_a Call> + 'life_a {
        self.calls.iter().filter(move |call| call.name == name)
    }

    #[must_use]
    #[inline]
    pub fn defines_repo(&self, repo: &str) -> bool {
        let rules: Vec<&str> = self
            .calls_named("use_repo_rule")
            .filter_map(|call| call.binding.as_deref())
            .collect();
        self.calls.iter().any(|call| match call.name.as_str() {
            "bazel_dep" | "module" => match call.arg("repo_name") {
                Some(value)
                    if value
                        .as_str_literal()
                        .is_none_or(|literal| !literal.value.is_empty()) =>
                {
                    call.str("repo_name") == Some(repo)
                }
                _ => call.str("name") == Some(repo),
            },
            "use_repo" => {
                call.named.iter().any(|entry| entry.0 == repo)
                    || call.positional.iter().skip(1).any(|value| {
                        value
                            .as_str_literal()
                            .is_some_and(|literal| literal.value == repo)
                    })
            }
            rule => rules.contains(&rule) && call.str("name") == Some(repo),
        })
    }

    #[must_use]
    #[inline]
    pub fn main_repo_files(
        &self,
        own: Option<&str>,
        is_file: &dyn Fn(&str) -> bool,
    ) -> BTreeSet<String> {
        let mut texts = Vec::new();
        for call in &self.calls {
            for value in &call.positional {
                collect_strings(value, &mut texts);
            }
            for entry in &call.named {
                collect_strings(&entry.1, &mut texts);
            }
        }
        texts
            .into_iter()
            .filter_map(|text| {
                main_repo_path(text, own).filter(|path| is_marked_label(text) || is_file(path))
            })
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn own_repo_name(&self) -> Option<&str> {
        let call = self.calls_named("module").next()?;
        call.str("repo_name")
            .filter(|name| !name.is_empty())
            .or_else(|| call.str("name"))
    }

    pub(crate) fn dx_tags<'life_a>(
        &'life_a self,
        lang: &str,
        name: &str,
        tag: &'life_a str,
    ) -> impl Iterator<Item = &'life_a Call> + 'life_a {
        let repo = self.repo_name(RUBY_MODULE).unwrap_or(RUBY_MODULE);
        self.tags_of(&format!("@{repo}//{lang}:extensions.bzl"), name, tag)
            .chain(self.tags_of(&format!("//{lang}:extensions.bzl"), name, tag))
    }

    #[must_use]
    #[inline]
    pub fn extension_bindings(&self, bzl: &str, name: &str) -> Vec<(&str, usize)> {
        self.calls_named("use_extension")
            .filter_map(|call| {
                if extension_arg(call, 0, "extension_bzl_file")? != bzl
                    || extension_arg(call, 1, "extension_name")? != name
                {
                    return None;
                }
                Some((call.binding.as_deref()?, call.line))
            })
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn extensions(&self) -> Vec<(&str, &str)> {
        self.calls_named("use_extension")
            .filter_map(|call| {
                Some((
                    extension_arg(call, 0, "extension_bzl_file")?,
                    extension_arg(call, 1, "extension_name")?,
                ))
            })
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn hub_bindings(&self, extension: &str, name: &str) -> Vec<(&str, usize)> {
        let Some(lang) = extension
            .strip_prefix("@rules_dx//")
            .and_then(|rest| rest.split_once(':'))
            .map(|(lang, _)| lang)
        else {
            return self.extension_bindings(extension, name);
        };
        let dx = self.repo_name(RUBY_MODULE).unwrap_or(RUBY_MODULE);
        let mut found = self.extension_bindings(&format!("@{dx}//{lang}:extensions.bzl"), name);
        found.extend(self.extension_bindings(&format!("//{lang}:extensions.bzl"), name));
        let upstream = match (lang, name) {
            ("rust", "cargo") => Some((RS_MODULE, "rs:extensions.bzl", "crate")),
            ("python", "uv") => Some((PY_MODULE, "uv:extensions.bzl", "uv")),
            ("javascript", "npm" | "pnpm") => Some((JS_MODULE, "npm:extensions.bzl", name)),
            ("dart", "pub") => Some((DART_MODULE, "dart/pub:extensions.bzl", "pub")),
            _ => None,
        };
        if let Some((module, file, ext)) = upstream {
            let repo = self.repo_name(module).unwrap_or(module);
            found.extend(self.extension_bindings(&format!("@{repo}//{file}"), ext));
        }
        found
    }

    #[inline]
    pub fn hub_locks(
        &self,
        extension: &str,
        name: &str,
        tag: &str,
        own: Option<&str>,
    ) -> Result<Vec<(&str, String)>, ModuleError> {
        const TAG: &str = "a hub lock tag";
        let tags: Vec<String> = self
            .hub_bindings(extension, name)
            .iter()
            .map(|found| format!("{}.{tag}", found.0))
            .collect();
        let mut locks = Vec::new();
        for call in self.calls.iter().filter(|call| tags.contains(&call.name)) {
            let lock = required(call, TAG, "lock")?;
            if let Some(path) = main_repo_path(lock, own) {
                locks.push((required(call, TAG, "name")?, path));
            }
        }
        Ok(locks)
    }

    #[inline]
    pub fn override_version(&self, name: &str) -> Result<&Str, ModuleError> {
        let call = self.single_version_override(name)?;
        match call.arg("version").map(Value::as_str_literal) {
            Some(Some(literal)) => Ok(literal),
            Some(None) => Err(ModuleError::OverrideComputedVersion {
                line: call.line,
                name: name.to_owned(),
            }),
            None if call.unpacked => Err(ModuleError::OverrideComputedVersion {
                line: call.line,
                name: name.to_owned(),
            }),
            None => Err(ModuleError::OverrideMissingVersion {
                line: call.line,
                name: name.to_owned(),
            }),
        }
    }

    #[must_use]
    #[inline]
    pub fn repo_name(&self, name: &str) -> Option<&str> {
        self.calls_named("bazel_dep")
            .find(|call| call.str("name") == Some(name))
            .and_then(|call| call.str("repo_name").or_else(|| call.str("name")))
    }

    #[inline]
    pub fn single_version_override(&self, name: &str) -> Result<&Call, ModuleError> {
        let mut found = Vec::new();
        for call in self.calls_named("single_version_override") {
            match call.arg("module_name").and_then(Value::as_str_literal) {
                Some(literal) => {
                    if literal.value == name {
                        found.push(call);
                    }
                }
                None => return Err(ModuleError::OverrideComputedName { line: call.line }),
            }
        }
        match found.as_slice() {
            &[] => Err(ModuleError::OverrideNotFound {
                name: name.to_owned(),
            }),
            &[call] => Ok(call),
            many => Err(ModuleError::OverrideAmbiguous {
                count: many.len(),
                name: name.to_owned(),
            }),
        }
    }

    #[must_use]
    #[inline]
    pub fn source(&self) -> &str {
        &self.source
    }

    pub(crate) fn tags<'life_a>(
        &'life_a self,
        module: &str,
        file: &str,
        name: &str,
        tag: &'life_a str,
    ) -> impl Iterator<Item = &'life_a Call> + 'life_a {
        let repo = self.repo_name(module).unwrap_or(module);
        self.tags_of(&format!("@{repo}//{file}"), name, tag)
    }

    pub(crate) fn tags_of<'life_a>(
        &'life_a self,
        label: &str,
        name: &str,
        tag: &'life_a str,
    ) -> impl Iterator<Item = &'life_a Call> + use<'life_a> {
        let proxies: Vec<&str> = self
            .calls_named("use_extension")
            .filter(|call| {
                extension_arg(call, 0, "extension_bzl_file") == Some(label)
                    && extension_arg(call, 1, "extension_name") == Some(name)
            })
            .filter_map(|call| call.binding.as_deref())
            .collect();
        self.calls.iter().filter(move |call| {
            matches!(call.name.rsplit_once('.'), Some((proxy, item_value)) if item_value == tag && proxies.contains(&proxy))
        })
    }

    #[must_use]
    #[inline]
    pub fn use_repos(&self, binding: &str) -> Vec<(&str, usize)> {
        let mut out = Vec::new();
        for call in self.calls_named("use_repo") {
            if call.positional.first().and_then(Value::as_ident) != Some(binding) {
                continue;
            }
            for value in call.positional.iter().skip(1) {
                if let Some(repo) = value.as_str_literal() {
                    out.push((repo.value.as_str(), call.line));
                }
            }
        }
        out
    }
}
