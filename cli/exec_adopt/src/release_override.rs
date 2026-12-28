use dx_error::DxError;
use dx_module_bazel::{
    MODULE_BAZEL, ModuleFile, RULES_DX, ReleaseSource, include_rel, load_with_includes,
    read_module, release_base, release_url,
};
use std::path::Path;

use crate::AdoptEnv;

#[derive(Clone, Copy)]
pub(crate) struct Releases<'input> {
    pub base: Option<&'input str>,
    pub source: &'input dyn Fn(&str) -> Result<Option<String>, DxError>,
}

impl<'input> Releases<'input> {
    pub(crate) fn of(env: &AdoptEnv<'input>) -> Self {
        Self {
            base: env.release_base,
            source: env.release_source,
        }
    }

    pub(crate) fn listing() -> Releases<'static> {
        fn assumed(_url: &str) -> Result<Option<String>, DxError> {
            Ok(Some(
                r#"{"integrity":"","strip_prefix":"","url":""}"#.to_owned(),
            ))
        }
        Releases {
            base: None,
            source: &assumed,
        }
    }

    pub(crate) fn url(&self, version: &str) -> Result<String, DxError> {
        let base = release_base(self.base).map_err(DxError::usage)?;
        Ok(release_url(&base, version, "source.json"))
    }

    pub(crate) fn published(&self, version: &str) -> Result<Option<ReleaseSource>, DxError> {
        let url = self.url(version)?;
        let failed = |detail: &str| {
            DxError::failure(format!(
                "cannot read {url}: {detail}; set DX_RELEASE_BASE_URL to a mirror, or add your own override for {RULES_DX} to {MODULE_BAZEL}"
            ))
        };
        let Some(text) = (self.source)(&url).map_err(|error| failed(error.message()))? else {
            return Ok(None);
        };
        let json: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| failed(&error.to_string()))?;
        let field = |name: &str| {
            json.get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| failed(&format!("no `{name}` string")))
        };
        Ok(Some(ReleaseSource {
            integrity: field("integrity")?,
            strip_prefix: field("strip_prefix")?,
            url: field("url")?,
        }))
    }
}

fn unreleased_dep(root: &Path, text: &str) -> Option<String> {
    let read_include = |label: &str| {
        let rel = include_rel("", label)?;
        read_module(&root.join(&rel)).map_err(|error| format!("{rel}: {error}"))
    };
    let files = load_with_includes(text, &read_include).ok()?;
    let calls = || files.iter().flat_map(ModuleFile::calls);
    let ours = calls().any(|call| call.name == "module" && call.str("name") == Some(RULES_DX));
    let overridden = calls()
        .any(|call| call.name.ends_with("_override") && call.str("module_name") == Some(RULES_DX));
    let mut deps =
        calls().filter(|call| call.name == "bazel_dep" && call.str("name") == Some(RULES_DX));
    let dep = deps.next()?;
    if ours || overridden || deps.next().is_some() {
        return None;
    }
    dep.str("version").map(str::to_owned)
}

pub(crate) enum Plan {
    Keep,
    Add(String),
    Unpublished(String),
}

pub(crate) fn plan(root: &Path, text: &str, releases: Releases<'_>) -> Result<Plan, DxError> {
    let Some(version) = unreleased_dep(root, text) else {
        return Ok(Plan::Keep);
    };
    let Some(release) = releases.published(&version)? else {
        return Ok(Plan::Unpublished(releases.url(&version)?));
    };
    ModuleFile::parse(text)
        .and_then(|module| module.append_release_override(&release))
        .map(Plan::Add)
        .map_err(|error| DxError::failure(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEP: &str =
        "module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";

    fn published(url: &str) -> Result<Option<String>, DxError> {
        Ok(Some(format!(
            "{{\"integrity\": \"sha256-new\", \"strip_prefix\": \"rules_dx-new\", \"url\": \"{url}.tar.gz\"}}"
        )))
    }

    fn missing(_url: &str) -> Result<Option<String>, DxError> {
        Ok(None)
    }

    fn unreachable_host(_url: &str) -> Result<Option<String>, DxError> {
        Err(DxError::failure("connection refused".to_owned()))
    }

    fn garbled(_url: &str) -> Result<Option<String>, DxError> {
        Ok(Some("{\"integrity\": \"sha256-new\"}".to_owned()))
    }

    fn planned(text: &str, source: &dyn Fn(&str) -> Result<Option<String>, DxError>) -> String {
        let scratch = dx_test_scratch::tempdir("dx-release-override-");
        match plan(scratch.path(), text, Releases { base: None, source }) {
            Ok(Plan::Keep) => "keep".to_owned(),
            Ok(Plan::Add(new)) => new,
            Ok(Plan::Unpublished(url)) => format!("unpublished {url}"),
            Err(error) => format!("error {}", error.message()),
        }
    }

    #[test]
    fn only_an_unreleased_dependency_without_an_override_gets_the_release() {
        for text in [
            "module(name = \"app\")\n",
            "module(name = \"rules_dx\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n",
            "bazel_dep(name = \"rules_dx\")\n",
            &format!("{DEP}local_path_override(module_name = \"rules_dx\", path = \"..\")\n"),
            &format!("{DEP}single_version_override(module_name = \"rules_dx\")\n"),
        ] {
            assert_eq!(planned(text, &unreachable_host), "keep", "{text}");
        }
    }

    #[test]
    fn a_published_release_is_appended_as_an_archive_override() {
        let new = planned(DEP, &published);
        assert!(new.starts_with(DEP), "{new}");
        let module = ModuleFile::parse(&new).expect("parses");
        let added = module
            .calls_named("archive_override")
            .next()
            .expect("override");
        assert_eq!(added.str("module_name"), Some(RULES_DX), "{new}");
        assert_eq!(added.str("integrity"), Some("sha256-new"), "{new}");
        assert_eq!(planned(&new, &unreachable_host), "keep", "{new}");
    }

    #[test]
    fn a_missing_release_differs_from_one_that_cannot_be_read() {
        let url = Releases::listing().url("1.0.0").expect("url");
        assert_eq!(planned(DEP, &missing), format!("unpublished {url}"));
        for source in [unreachable_host, garbled] {
            let outcome = planned(DEP, &source);
            assert!(
                outcome.starts_with(&format!("error cannot read {url}: ")),
                "{outcome}"
            );
        }
    }
}
