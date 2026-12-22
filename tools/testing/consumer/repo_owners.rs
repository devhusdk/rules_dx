extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use dx_module_bazel::{ModuleFile, Value as Argument};
use dx_path::label::{Label, Repo};
use serde_json::Value;

#[derive(Debug)]
pub struct RepoOwners {
    pinned: BTreeMap<String, String>,
    words: BTreeMap<String, BTreeSet<String>>,
}

impl RepoOwners {
    #[inline]
    pub fn new(module: &str, manifests: &BTreeMap<String, Value>) -> Result<Self, String> {
        let file = ModuleFile::parse(module).map_err(|error| format!("MODULE.bazel: {error}"))?;
        let mut pinned = BTreeMap::new();
        for call in file.calls() {
            if let (Some(binding), Some(label)) = (
                call.binding.as_deref(),
                call.positional.first().and_then(Argument::as_str_literal),
            ) && call.name == "use_extension"
                && let Some(lang) = language(&label.value, manifests)
            {
                pinned.extend(
                    file.use_repos(binding)
                        .into_iter()
                        .map(|(repo, _)| (repo.to_owned(), lang.to_owned())),
                );
            }
            if let (Some(repo), Some(pins)) = (call.str("name"), call.str("pins"))
                && let Some(lang) = language(pins, manifests)
            {
                let _previous = pinned.insert(repo.to_owned(), lang.to_owned());
            }
        }
        let mut words: BTreeMap<String, BTreeSet<String>> = manifests
            .keys()
            .map(|lang| (lang.clone(), BTreeSet::from([lang.clone()])))
            .collect();
        for (lang, manifest) in manifests {
            for extension in file_extensions(manifest) {
                if !manifests.contains_key(extension) {
                    let _new = words
                        .entry(extension.to_owned())
                        .or_default()
                        .insert(lang.clone());
                }
            }
        }
        Ok(Self { pinned, words })
    }

    #[inline]
    #[must_use]
    pub fn owner(&self, repo: &str) -> Option<&str> {
        if let Some(lang) = self.pinned.get(repo) {
            return Some(lang);
        }
        let word = match repo.split_once("rules_") {
            Some((_, rest)) => rest.split('_').next()?,
            None => repo.split('_').next()?,
        };
        let langs = self.words.get(word)?;
        (langs.len() == 1)
            .then(|| langs.first().map(String::as_str))
            .flatten()
    }

    #[inline]
    #[must_use]
    pub fn canonical_owner(&self, canonical: &str) -> Option<&str> {
        canonical.rsplit('+').find_map(|part| self.owner(part))
    }
}

fn file_extensions(manifest: &Value) -> impl Iterator<Item = &str> {
    ["quality", "docs"]
        .into_iter()
        .filter_map(move |key| manifest.get(key)?.get("file_extensions")?.as_array())
        .flatten()
        .filter_map(|extension| extension.as_str()?.strip_prefix('.'))
}

fn language<'text>(label: &'text str, manifests: &BTreeMap<String, Value>) -> Option<&'text str> {
    let parsed = Label::parse(label).filter(|parsed| parsed.repo == Repo::Local)?;
    let dir = parsed.package.split('/').next()?;
    manifests.contains_key(dir).then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MODULE: &str = "nvcc = use_extension(\"//cuda:extensions.bzl\", \"cuda\")\n\
        use_repo(nvcc, \"cuda\", \"nvcc_hub\")\n\
        shared = use_extension(\"//core:extensions.bzl\", \"dx_pins\")\n\
        use_repo(shared, \"sources\")\n\
        shared.archive(name = \"rules_native\", pins = \"//cuda:pins.json\")\n\
        shared.archive(name = \"tools\", pins = \"//core/quality:lock.json\")\n\
        other = use_extension(\"@upstream//cuda:extensions.bzl\", \"cuda\")\n\
        use_repo(other, \"foreign\")\n";

    fn owners() -> RepoOwners {
        let manifests = BTreeMap::from([
            (
                "cc".to_owned(),
                json!({"quality": {"file_extensions": [".h", ".cu"]}}),
            ),
            (
                "cuda".to_owned(),
                json!({"quality": {"file_extensions": [".h", ".cu"]}}),
            ),
            (
                "javascript".to_owned(),
                json!({"docs": {"file_extensions": [".js"]}}),
            ),
        ]);
        RepoOwners::new(MODULE, &manifests).expect("the module file parses")
    }

    #[test]
    fn a_repo_declared_with_a_language_extension_or_pin_file_is_the_languages() {
        let owners = owners();
        for repo in ["cuda", "nvcc_hub", "rules_native"] {
            assert_eq!(owners.owner(repo), Some("cuda"), "{repo}");
        }
        for repo in ["sources", "tools", "foreign"] {
            assert_eq!(owners.owner(repo), None, "{repo}");
        }
    }

    #[test]
    fn a_rule_set_is_owned_by_the_language_or_file_extension_it_names() {
        let owners = owners();
        assert_eq!(owners.owner("rules_cc"), Some("cc"));
        assert_eq!(owners.owner("cc_support"), Some("cc"));
        assert_eq!(owners.owner("rules_cc_autoconf"), Some("cc"));
        assert_eq!(owners.owner("aspect_rules_js"), Some("javascript"));
        assert_eq!(owners.owner("rules_h"), None);
        assert_eq!(owners.owner("bazel_skylib"), None);
    }

    #[test]
    fn a_canonical_repo_is_owned_through_its_own_name_its_extension_or_its_module() {
        let owners = owners();
        for repo in [
            "rules_dx++shared+nvcc_hub",
            "rules_dx++cuda+sources",
            "rules_cuda++toolchains+sources",
            "rules_cuda+",
        ] {
            assert_eq!(owners.canonical_owner(repo), Some("cuda"), "{repo}");
        }
        assert_eq!(owners.canonical_owner("rules_cuda++x+cc_tools"), Some("cc"));
        for repo in ["_main", "bazel_skylib+", "rules_dx++shared+tools"] {
            assert_eq!(owners.canonical_owner(repo), None, "{repo}");
        }
    }

    #[test]
    fn a_module_file_that_does_not_parse_is_an_error() {
        let error = RepoOwners::new("use_repo(\n", &BTreeMap::new()).expect_err("no call end");
        assert!(error.starts_with("MODULE.bazel: "), "{error}");
    }
}
