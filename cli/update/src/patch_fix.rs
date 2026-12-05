use alloc::collections::BTreeMap;
use core::cmp::Ordering;
use dx_module_bazel::{ModuleError, ModuleFile, Value, compare_module_versions};

/// The upstream script constant.
pub const UPSTREAM_SCRIPT: &str = "patches/upstream.py";

/// The upstream target constant.
pub const UPSTREAM_TARGET: &str = "//patches:upstream";

/// The readme constant.
pub const README: &str = "patches/README.md";

/// The readme target constant.
pub const README_TARGET: &str = "//patches:update_readme";

/// The users constant.
pub const USERS: &str = "patches/users.bzl";

const MODULE_LIST: &str = "USER_MODULES";

const BCR_MERGED: &str = "the BCR";

#[derive(Clone, Debug, Eq, PartialEq)]
/// The patch type.
pub struct Patch {
    /// The label field.
    pub label: String,
    /// The module field.
    pub module: String,
    /// The path field.
    pub path: String,
}

impl Patch {
    #[must_use]
    /// File.
    #[inline]
    pub fn file(&self) -> &str {
        self.path
            .rsplit_once('/')
            .map_or(&self.path, |(_, file)| file)
    }
    #[must_use]
    /// Package.
    #[inline]
    pub fn package(&self) -> &str {
        self.path
            .rsplit_once('/')
            .map_or("", |(package, _)| package)
    }
}

fn patches(module: &ModuleFile) -> Vec<Patch> {
    module
        .calls_named("single_version_override")
        .filter_map(|call| Some((call.str("module_name")?, call)))
        .flat_map(|(name, call)| {
            call.str_list("patches")
                .into_iter()
                .filter_map(move |label| {
                    let (package, file) = label.strip_prefix("//")?.split_once(':')?;
                    Some(Patch {
                        module: name.to_owned(),
                        label: label.to_owned(),
                        path: format!("{package}/{file}"),
                    })
                })
        })
        .collect()
}

/// Parse released.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_released(text: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|value| {
            value
                .as_object()?
                .iter()
                .map(|(path, tags)| {
                    let tags = tags
                        .as_array()?
                        .iter()
                        .map(|tag| tag.as_str().map(str::to_owned))
                        .collect::<Option<Vec<_>>>()?;
                    Some((path.clone(), tags))
                })
                .collect()
        })
        .ok_or_else(|| format!("{UPSTREAM_TARGET} wrote no map of patch paths to release tags"))
}

#[must_use]
/// Fixed in.
#[inline]
pub fn fixed_in(tags: &[String], version: &str) -> bool {
    !tags.is_empty()
        && tags.iter().all(|tag| {
            tag == BCR_MERGED
                || tag
                    .find(|ch: char| ch.is_ascii_digit())
                    .is_some_and(|start| {
                        tag.get(start..).is_some_and(|tag| {
                            compare_module_versions(tag, version) != Ordering::Greater
                        })
                    })
        })
}

/// Drop patch.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn drop_patch(module: &str, patch: &Patch) -> Result<String, ModuleError> {
    ModuleFile::parse(module)?.without_override_patch(&patch.module, &patch.label)
}

/// Drop export.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn drop_export(build: &str, patch: &Patch) -> Result<String, ModuleError> {
    ModuleFile::parse_build(build)?.without_exported_file(patch.file())
}

#[must_use]
/// Drop readme row.
#[inline]
pub fn drop_readme_row(readme: &str, patch: &Patch) -> String {
    let module = format!("| `{}` |", patch.module);
    let file = format!("| `{}` |", patch.file());
    readme
        .split_inclusive('\n')
        .filter(|line| !(line.starts_with(&module) && line.contains(&file)))
        .collect()
}

#[must_use]
/// Drop users module.
#[inline]
pub fn drop_users_module(users: &str, module: &str) -> String {
    without_entry(users, &[MODULE_LIST], module)
}

fn without_entry(text: &str, lists: &[&str], key: &str) -> String {
    let quoted = format!("\"{key}\"");
    let mut out = String::with_capacity(text.len());
    let mut block: Option<(&str, &str, Vec<&str>)> = None;
    for line in text.split_inclusive('\n') {
        if let Some((ref mut header, ref mut close, ref mut kept)) = block {
            if line.trim_end() == *close {
                if kept.is_empty() {
                    let (name, _) = header.split_once(" = ").unwrap_or((header, ""));
                    out.push_str(name);
                    out.push_str(if *close == "}" { " = {}\n" } else { " = []\n" });
                } else {
                    out.push_str(header);
                    for entry in kept.iter() {
                        out.push_str(entry);
                    }
                    out.push_str(line);
                }
                block = None;
            } else {
                let entry = line.trim_start();
                let listed = entry
                    .strip_prefix(quoted.as_str())
                    .is_some_and(|rest| rest.starts_with(',') || rest.starts_with(':'));
                if !listed {
                    kept.push(line);
                }
            }
            continue;
        }
        let opened = lists.iter().find_map(|name| {
            let rest = line.trim_end().strip_prefix(name)?.strip_prefix(" = ")?;
            match rest {
                "[" => Some("]"),
                "{" => Some("}"),
                _ => None,
            }
        });
        match opened {
            Some(close) => block = Some((line, close, Vec::new())),
            None => out.push_str(line),
        }
    }
    out
}

#[must_use]
/// Overrides with patches.
#[inline]
pub fn overrides_with_patches(module: &ModuleFile) -> BTreeMap<String, Vec<Patch>> {
    let mut found: BTreeMap<String, Vec<Patch>> = BTreeMap::new();
    for patch in patches(module) {
        found.entry(patch.module.clone()).or_default().push(patch);
    }
    found
}

#[must_use]
/// Override versions.
#[inline]
pub fn override_versions(module: &ModuleFile) -> BTreeMap<String, String> {
    module
        .calls_named("single_version_override")
        .filter_map(|call| {
            let Some(Value::Str(version)) = call.arg("version") else {
                return None;
            };
            Some((call.str("module_name")?.to_owned(), version.value.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODULE: &str = "bazel_dep(name = \"m\", version = \"1.0.0\")\n\nsingle_version_override(\n    module_name = \"m\",\n    patch_strip = 1,\n    patches = [\n        \"//patches/m:a.patch\",\n        \"//patches/m:b.patch\",\n        \"@other//patches:c.patch\",\n    ],\n    version = \"1.0.0\",\n)\n\nsingle_version_override(\n    module_name = \"plain\",\n    version = \"2.0.0\",\n)\n";

    const USERS_BZL: &str = "USER_MODULES = {\n    \"m\": \"m\",\n    \"mm\": \"mm\",\n}\n\ndef _impl(ctx):\n    \"m\",\n";

    fn module() -> ModuleFile {
        ModuleFile::parse(MODULE).expect("parses")
    }

    fn tags(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|tag| (*tag).to_owned()).collect()
    }

    #[test]
    fn patches_are_the_local_labels_of_each_override() {
        let found = overrides_with_patches(&module());
        let paths: Vec<_> = found["m"].iter().map(|patch| patch.path.as_str()).collect();
        assert_eq!(paths, ["patches/m/a.patch", "patches/m/b.patch"]);
        assert_eq!(found["m"][0].package(), "patches/m");
        assert_eq!(found["m"][0].file(), "a.patch");
        assert!(!found.contains_key("plain"));
        let versions = override_versions(&module());
        assert_eq!(versions["m"], "1.0.0");
        assert_eq!(versions["plain"], "2.0.0");
    }

    #[test]
    fn a_patch_is_fixed_when_every_ref_is_in_a_release_at_or_below_the_version() {
        assert!(fixed_in(&tags(&["v1.2.0"]), "1.2.0"));
        assert!(fixed_in(&tags(&["1.1.0", "the BCR"]), "1.2.0.bcr.1"));
        assert!(fixed_in(&tags(&["rules_x-v1.0.0"]), "1.2.0"));
        assert!(!fixed_in(&tags(&["v1.3.0"]), "1.2.0"));
        assert!(!fixed_in(&tags(&["v1.0.0", "v1.3.0"]), "1.2.0"));
        assert!(!fixed_in(&tags(&["nightly"]), "1.2.0"));
        assert!(!fixed_in(&[], "1.2.0"));
    }

    #[test]
    fn released_maps_paths_to_tags() {
        let found = parse_released("{\"patches/m/a.patch\": [\"v2\", \"the BCR\"]}").expect("map");
        assert_eq!(found["patches/m/a.patch"], tags(&["v2", "the BCR"]));
        for bad in ["[]", "{\"a\": \"v2\"}", "{\"a\": [2]}", "not json"] {
            assert_eq!(
                parse_released(bad).expect_err(bad),
                "//patches:upstream wrote no map of patch paths to release tags",
            );
        }
    }

    #[test]
    fn dropping_a_patch_edits_the_override_the_build_and_the_readme() {
        let patch = &overrides_with_patches(&module())["m"][0];
        let module = drop_patch(MODULE, patch).expect("drops");
        assert!(!module.contains("a.patch") && module.contains("b.patch"));
        let build = drop_export(
            "exports_files([\n    \"a.patch\",\n    \"b.patch\",\n])\n",
            patch,
        )
        .expect("drops");
        assert_eq!(build, "exports_files([\n    \"b.patch\",\n])\n");
        let readme = "| Module | Version | Patches | Why |\n| `m` | 1.0.0 | `a.patch` | a |\n| `m` | 1.0.0 | `b.patch` | b |\n| `n` | 1.0.0 | `a.patch` | n |\n";
        assert_eq!(
            drop_readme_row(readme, patch),
            "| Module | Version | Patches | Why |\n| `m` | 1.0.0 | `b.patch` | b |\n| `n` | 1.0.0 | `a.patch` | n |\n",
        );
    }

    #[test]
    fn dropping_a_module_takes_it_off_the_users_list() {
        assert_eq!(
            drop_users_module(USERS_BZL, "m"),
            "USER_MODULES = {\n    \"mm\": \"mm\",\n}\n\ndef _impl(ctx):\n    \"m\",\n",
        );
        assert_eq!(
            drop_users_module("USER_MODULES = {\n    \"m\": \"m\",\n}\n", "m"),
            "USER_MODULES = {}\n",
        );
    }
}
