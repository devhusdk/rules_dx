#[cfg(test)]
mod tests {
    use super::*;

    fn core(version: &str) -> String {
        format!("module(\n    name = \"rules_dx\",\n    version = \"{version}\",\n)\n")
    }

    #[test]
    fn the_module_version_may_match_the_tag() {
        module_version_error(&core("1.2.3"), "1.2.3").expect("versions");
    }

    #[test]
    fn the_module_version_must_match_the_tag() {
        let error = module_version_error(&core("1.2.2"), "1.2.3").expect_err("core");
        assert!(matches!(error, ModuleError::VersionMismatch { .. }));
        let error = error.to_string();
        assert!(error.contains("MODULE.bazel module() version"), "{error}");
        assert!(error.ends_with("land the version bump first"), "{error}");
    }

    #[test]
    fn released_rule_set_deps_pass() {
        let text = format!(
            "{}\nbazel_dep(name = \"rules_php\", version = \"0.1.0\")\nlocal_path_override(module_name = \"bcr_only\", path = \"x\")\n",
            core("1.2.3")
        );
        root_only_override_error(&text).expect("no overridden dep");
    }

    #[test]
    fn a_rule_set_dep_with_local_path_override_fails_and_is_named() {
        let text = format!(
            "{}\nbazel_dep(name = \"rules_php\", version = \"0.1.0\")\nbazel_dep(name = \"rules_lua\", version = \"0.1.0\")\nlocal_path_override(\n    module_name = \"rules_lua\",\n    path = \"../rules_lua\",\n)\n",
            core("1.2.3")
        );
        let error = root_only_override_error(&text).expect_err("override");
        assert!(
            matches!(&error, ModuleError::RootOnlyOverride { overrides } if overrides == &[("rules_lua".to_owned(), "local_path_override")])
        );
        let error = error.to_string();
        assert!(
            error.contains("bazel_dep rules_lua with local_path_override"),
            "{error}"
        );
        assert!(!error.contains("rules_php"), "{error}");
    }

    #[test]
    fn a_rule_set_dep_with_git_override_fails_and_is_named() {
        let text = format!(
            "{}\nbazel_dep(name = \"rules_qt\", version = \"0.1.0\")\ngit_override(\n    module_name = \"rules_qt\",\n    remote = \"https://example.com/rules_qt.git\",\n    commit = \"0123456789abcdef0123456789abcdef01234567\",\n)\n",
            core("1.2.3")
        );
        let error = root_only_override_error(&text).expect_err("override");
        assert!(
            matches!(&error, ModuleError::RootOnlyOverride { overrides } if overrides == &[("rules_qt".to_owned(), "git_override")])
        );
        let error = error.to_string();
        assert!(
            error.contains("bazel_dep rules_qt with git_override"),
            "{error}"
        );
    }

    #[test]
    fn local_and_git_overrides_are_named_together() {
        let text = format!(
            "{}\nbazel_dep(name = \"rules_lua\", version = \"0.1.0\")\nbazel_dep(name = \"rules_qt\", version = \"0.1.0\")\nlocal_path_override(module_name = \"rules_lua\", path = \"../rules_lua\")\ngit_override(module_name = \"rules_qt\", remote = \"https://example.com/rules_qt.git\", commit = \"0123456789abcdef0123456789abcdef01234567\")\n",
            core("1.2.3")
        );
        let error = root_only_override_error(&text)
            .expect_err("overrides")
            .to_string();
        assert!(
            error.contains(
                "overrides bazel_dep rules_lua with local_path_override, bazel_dep rules_qt with git_override;"
            ),
            "{error}"
        );
    }

    #[test]
    fn archive_override_on_a_bazel_dep_passes() {
        let text = format!(
            "{}\nbazel_dep(name = \"rules_cc\", version = \"0.1.0\")\narchive_override(module_name = \"rules_cc\", urls = [\"https://example.com/rules_cc.tar.gz\"], integrity = \"sha256-x\")\n",
            core("1.2.3")
        );
        root_only_override_error(&text).expect("archive_override is copied into release cells");
    }

    #[test]
    fn an_override_of_a_dev_only_dep_passes() {
        for function in ROOT_ONLY_OVERRIDES {
            let text = format!(
                "{}\nbazel_dep(name = \"fixture\", dev_dependency = True)\n{function}(module_name = \"fixture\", path = \"tests/fixture\")\n",
                core("1.2.3")
            );
            root_only_override_error(&text).expect("a consumer never sees the dep");
        }
    }

    #[test]
    fn an_override_fails_unless_the_dep_is_surely_dev_only() {
        for deps in [
            "bazel_dep(name = \"fixture\", dev_dependency = False)",
            "bazel_dep(name = \"fixture\", dev_dependency = DEV)",
            "bazel_dep(name = \"fixture\", version = \"1.0.0\")\nbazel_dep(name = \"fixture\", dev_dependency = True, repo_name = \"dev\")",
        ] {
            let text = format!(
                "{}\n{deps}\nlocal_path_override(module_name = \"fixture\", path = \"tests/fixture\")\n",
                core("1.2.3")
            );
            let error = root_only_override_error(&text).expect_err(deps);
            assert!(
                matches!(&error, ModuleError::RootOnlyOverride { overrides } if overrides == &[("fixture".to_owned(), "local_path_override")]),
                "{deps}: {error}"
            );
        }
    }

    #[test]
    fn git_override_on_a_module_that_is_no_bazel_dep_passes() {
        let text = format!(
            "{}\nbazel_dep(name = \"rules_php\", version = \"0.1.0\")\ngit_override(module_name = \"bcr_only\", remote = \"https://example.com/x.git\", commit = \"0123456789abcdef0123456789abcdef01234567\")\n",
            core("1.2.3")
        );
        root_only_override_error(&text).expect("no overridden dep");
    }
}

use dx_module_bazel::{Call, ModuleFile, Value};

const ROOT_ONLY_OVERRIDES: [&str; 2] = ["local_path_override", "git_override"];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModuleError {
    #[error("release: cannot read MODULE.bazel: {0}")]
    Parse(#[from] dx_module_bazel::ModuleError),
    #[error("release: MODULE.bazel overrides {}; depend on a released version first", override_list(.overrides))]
    RootOnlyOverride {
        overrides: Vec<(String, &'static str)>,
    },
    #[error(
        "release: MODULE.bazel module() version is {have:?}, want {want:?}; land the version bump first"
    )]
    VersionMismatch { have: String, want: String },
}

fn override_list(overrides: &[(String, &'static str)]) -> String {
    overrides
        .iter()
        .map(|(module, function)| format!("bazel_dep {module} with {function}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn is_dev(dep: &Call) -> bool {
    dep.arg("dev_dependency").and_then(Value::as_ident) == Some("True")
}

#[inline]
pub fn module_version_error(text: &str, version: &str) -> Result<(), ModuleError> {
    let module = ModuleFile::parse(text)?;
    let have = module
        .calls_named("module")
        .find_map(|call| call.str("version"))
        .unwrap_or_default();
    if have != version {
        return Err(ModuleError::VersionMismatch {
            have: have.to_owned(),
            want: version.to_owned(),
        });
    }
    Ok(())
}

#[inline]
pub fn root_only_override_error(text: &str) -> Result<(), ModuleError> {
    let module = ModuleFile::parse(text)?;
    let shipped: Vec<&str> = module
        .calls_named("bazel_dep")
        .filter(|dep| !is_dev(dep))
        .filter_map(|dep| dep.str("name"))
        .collect();
    let overrides: Vec<(String, &'static str)> = ROOT_ONLY_OVERRIDES
        .iter()
        .flat_map(|&function| {
            module
                .calls_named(function)
                .filter_map(|call| call.str("module_name"))
                .filter(|name| shipped.contains(name))
                .map(move |name| (name.to_owned(), function))
        })
        .collect();
    if overrides.is_empty() {
        return Ok(());
    }
    Err(ModuleError::RootOnlyOverride { overrides })
}
