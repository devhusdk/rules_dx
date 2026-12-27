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
                    file.repo_imports(binding)
                        .into_iter()
                        .map(|import| (import.repo, lang.to_owned())),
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
    pub fn owned_by<'repo>(
        &self,
        lang: &str,
        canonical: &'repo BTreeSet<String>,
    ) -> Vec<&'repo str> {
        canonical
            .iter()
            .map(String::as_str)
            .filter(|repo| repo.split('+').any(|part| self.owner(part) == Some(lang)))
            .collect()
    }
}

fn file_extensions(manifest: &Value) -> impl Iterator<Item = &str> {
    manifest
        .get("quality")
        .and_then(|quality| quality.get("file_extensions")?.as_array())
        .into_iter()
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

    const MODULE: &str = "nvcc = use_extension(\"//cuda/private:extensions.bzl\", \"cuda\")\n\
        use_repo(nvcc, \"cuda\", \"nvcc_hub\")\n\
        shared = use_extension(\"//core/private:pins_extension.bzl\", \"dx_pins\")\n\
        use_repo(shared, \"sources\")\n\
        shared.archive(name = \"rules_native\", pins = \"//cuda:pins.json\")\n\
        shared.archive(name = \"tools\", pins = \"//core/quality:lock.json\")\n\
        other = use_extension(\"@upstream//cuda/private:extensions.bzl\", \"cuda\")\n\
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
                json!({"quality": {"file_extensions": [".js"]}}),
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
    fn a_canonical_repo_is_owned_through_its_module_extension_or_name() {
        let fetched = [
            "aspect_rules_js++npm+hub",
            "bazel_skylib+",
            "rules_cc+",
            "rules_dx++cuda+toolchains",
            "rules_dx++dx_pins+rules_native",
            "rules_dx++dx_pins+sources",
        ]
        .map(str::to_owned)
        .into();
        assert_eq!(
            owners().owned_by("cuda", &fetched),
            [
                "rules_dx++cuda+toolchains",
                "rules_dx++dx_pins+rules_native"
            ]
        );
        assert_eq!(
            owners().owned_by("javascript", &fetched),
            ["aspect_rules_js++npm+hub"]
        );
        assert_eq!(owners().owned_by("cc", &fetched), ["rules_cc+"]);
    }

    #[test]
    fn a_module_file_that_does_not_parse_is_an_error() {
        let error = RepoOwners::new("use_repo(\n", &BTreeMap::new()).expect_err("no call end");
        assert!(error.starts_with("MODULE.bazel: "), "{error}");
    }
}
