use alloc::collections::BTreeMap;
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Output {
    pub(crate) projects: Vec<Project>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Project {
    pub(crate) android: Option<Android>,
    pub(crate) boms: Vec<Library>,
    pub(crate) compiler_plugins: Vec<String>,
    pub(crate) error: Option<String>,
    pub(crate) excluded: Vec<String>,
    pub(crate) file: String,
    pub(crate) filtered: Vec<String>,
    pub(crate) jars: Vec<String>,
    pub(crate) jvm_args: Vec<String>,
    pub(crate) kotlin_options: Vec<String>,
    pub(crate) libraries: Vec<Library>,
    pub(crate) listed: bool,
    pub(crate) makes_plugins: bool,
    pub(crate) managed: Vec<String>,
    pub(crate) module: Option<String>,
    pub(crate) native_build: bool,
    pub(crate) opt_ins: Vec<String>,
    pub(crate) plugins: Vec<String>,
    pub(crate) processors: Vec<String>,
    pub(crate) options: Vec<String>,
    pub(crate) profiles: BTreeMap<String, Vec<String>>,
    pub(crate) repositories: Vec<String>,
    pub(crate) runtime_projects: Vec<String>,
    pub(crate) scala: Option<String>,
    pub(crate) system: Vec<Library>,
    pub(crate) test_env: BTreeMap<String, String>,
    pub(crate) test_options: Vec<String>,
    pub(crate) test_processors: Vec<String>,
    pub(crate) test_projects: Vec<String>,
    pub(crate) test_properties: BTreeMap<String, String>,
    pub(crate) unfetched: Vec<String>,
    pub(crate) unused: Vec<String>,
    pub(crate) unwired_processors: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Android {
    pub(crate) application_id: Option<String>,
    pub(crate) build_types: Vec<String>,
    pub(crate) min_sdk: Option<u32>,
    pub(crate) namespace: String,
    pub(crate) product_flavors: Vec<String>,
    pub(crate) target_sdk: Option<u32>,
    pub(crate) version_code: Option<u64>,
    pub(crate) version_name: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Library {
    pub(crate) artifact: String,
    pub(crate) classifier: Option<String>,
    pub(crate) exclusions: Vec<String>,
    pub(crate) file: Option<String>,
    pub(crate) group: String,
    pub(crate) line: Option<u32>,
    pub(crate) packaging: Option<String>,
    pub(crate) pinned: bool,
    pub(crate) runtime: bool,
    pub(crate) test_runtime: bool,
    pub(crate) unresolved: Option<String>,
    pub(crate) version: Option<String>,
}

impl Library {
    pub(crate) fn key(&self) -> Key {
        let (packaging, classifier) = match self.packaging.as_deref() {
            None | Some("jar" | "bundle" | "maven-plugin" | "ejb") => {
                (None, self.classifier.clone())
            }
            Some("test-jar") => (
                None,
                Some(
                    self.classifier
                        .clone()
                        .unwrap_or_else(|| "tests".to_owned()),
                ),
            ),
            Some(other) => (Some(other.to_owned()), self.classifier.clone()),
        };
        Key {
            module: self.module(),
            classifier: classifier.filter(|text| !text.is_empty()),
            packaging,
        }
    }

    pub(crate) fn module(&self) -> String {
        format!("{}:{}", self.group, self.artifact)
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Key {
    pub(crate) module: String,
    pub(crate) classifier: Option<String>,
    pub(crate) packaging: Option<String>,
}
