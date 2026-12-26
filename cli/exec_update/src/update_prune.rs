use super::update_unused::{Source, Unused, maven_artifacts};
use alloc::collections::BTreeMap;
use dx_depcheck::{Removal, entry_lines, remove_entry};
use dx_ecosystems::Language;
use dx_error::DxError;
use std::fs;
use std::path::Path;

#[derive(Debug, Default)]
pub(super) struct Pruned {
    pub refused: Vec<Unused>,
    pub removed: Vec<Unused>,
}

pub(super) fn prune(workspace: &Path, unused: &[Unused]) -> Result<Pruned, DxError> {
    let mut by_manifest: BTreeMap<&str, Vec<&Unused>> = BTreeMap::new();
    for item in unused {
        by_manifest.entry(&item.manifest).or_default().push(item);
    }
    let mut pruned = Pruned::default();
    for (manifest, items) in by_manifest {
        let path = workspace.join(manifest);
        let before = fs::read_to_string(&path)
            .map_err(|err| DxError::from_io(format!("{manifest}: {err}"), &err))?;
        let mut text = before.clone();
        let mut refused = Vec::new();
        for item in items {
            match removal(&path, &text, item) {
                Removal::Absent => {}
                Removal::Refused => refused.push(item),
                Removal::Removed(left) => {
                    text = left;
                    pruned.removed.push(item.clone());
                }
            }
        }
        if text != before {
            dx_atomic_fs::write_atomic(&path, text.as_bytes())
                .map_err(|err| DxError::from_io(format!("{manifest}: {err}"), &err))?;
        }
        pruned
            .refused
            .extend(refused.into_iter().map(|item| Unused {
                line: current_line(&path, &text, item),
                ..item.clone()
            }));
    }
    for items in [&mut pruned.refused, &mut pruned.removed] {
        items.sort_by(|first, second| (&first.set, &first.name).cmp(&(&second.set, &second.name)));
    }
    Ok(pruned)
}

fn removal(path: &Path, text: &str, item: &Unused) -> Removal {
    match item.source {
        Source::Manifest(language) => remove_entry(text, &item.name, language, &|changed| {
            declared(path, changed, language)
        }),
        Source::Maven(ref repository) => {
            remove_entry(text, &item.name, Language::Java, &|changed| {
                maven_artifacts(changed, repository)
            })
        }
    }
}

fn current_line(path: &Path, text: &str, item: &Unused) -> usize {
    let lines = match item.source {
        Source::Manifest(language) => entry_lines(text, &item.name, &|changed| {
            declared(path, changed, language)
        }),
        Source::Maven(ref repository) => entry_lines(text, &item.name, &|changed| {
            maven_artifacts(changed, repository)
        }),
    };
    lines.first().copied().unwrap_or(item.line)
}

fn declared(
    path: &Path,
    text: &str,
    language: Language,
) -> Option<BTreeMap<String, dx_depcheck::DepInfo>> {
    let deps = dx_depcheck::own_deps(language, path, text).ok()?;
    Some(
        deps.into_values()
            .map(|dep| (dep.raw.clone(), dep))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::slice;
    use dx_ecosystems::Ecosystem;

    fn item(ecosystem: Ecosystem, name: &str, manifest: &str, line: usize) -> Unused {
        Unused {
            label: None,
            set: "s".to_owned(),
            name: name.to_owned(),
            manifest: manifest.to_owned(),
            line,
            source: Source::Manifest(Language::of_ecosystem(ecosystem, None).unwrap()),
        }
    }

    type Exact<'text> = (Ecosystem, &'text str, &'text str, Option<&'text str>);

    #[test]
    fn prune_deletes_the_entry_itself_or_nothing() {
        let cases: [Exact<'_>; 4] = [
            (
                Ecosystem::Npm,
                "semver",
                "{\n  \"devDependencies\": {\n    \"@types/semver\": \"7.0.0\",\n    \"semver\": \"7.0.0\"\n  }\n}\n",
                Some("{\n  \"devDependencies\": {\n    \"@types/semver\": \"7.0.0\"\n  }\n}\n"),
            ),
            (
                Ecosystem::Npm,
                "prettier",
                "{\n  \"scripts\": {\n    \"fmt\": \"prettier .\"\n  },\n  \"dependencies\": {\n    \"prettier\": \"3.0.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n",
                Some(
                    "{\n  \"scripts\": {\n    \"fmt\": \"prettier .\"\n  },\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n",
                ),
            ),
            (
                Ecosystem::Uv,
                "requests",
                "[project]\nname = \"x\"\ndependencies = [\n  \"requests\", \"flask\",\n]\n",
                None,
            ),
            (
                Ecosystem::Uv,
                "requests",
                "[project]\nname = \"x\"\ndependencies = [\"requests\", \"flask\"]\n",
                None,
            ),
        ];
        for (ecosystem, name, before, after) in cases {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let manifest = ecosystem.manifest_name();
            let path = dir.path().join(manifest);
            fs::write(&path, before).unwrap();
            let language = Language::of_ecosystem(ecosystem, None).unwrap();
            let line = dx_depcheck::declared(language, &path)
                .unwrap()
                .into_iter()
                .find(|dep| dep.name == name)
                .unwrap()
                .line;
            let found = item(ecosystem, name, manifest, line);
            let pruned = prune(dir.path(), slice::from_ref(&found)).unwrap();
            let (removed, refused) = if after.is_some() {
                (vec![found], Vec::new())
            } else {
                (Vec::new(), vec![found])
            };
            assert_eq!(pruned.removed, removed, "{before}");
            assert_eq!(pruned.refused, refused, "{before}");
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                after.unwrap_or(before),
                "{name}"
            );
        }
    }

    type Row<'text> = (
        Ecosystem,
        &'text str,
        &'text [(&'text str, usize)],
        &'text [&'text str],
        &'text str,
    );

    #[test]
    fn prune_drops_only_the_named_lines_and_keeps_the_manifest_valid() {
        let cargo = Ecosystem::Cargo;
        let npm = Ecosystem::Npm;
        let cases: [Row<'_>; 6] = [
            (
                cargo,
                "[dependencies]\nserde = \"1\"\nregex = \"1\"\n\n[dependencies.big]\nversion = \"1\"\n",
                &[("regex", 3), ("big", 5)],
                &["regex"],
                "[dependencies]\nserde = \"1\"\n\n[dependencies.big]\nversion = \"1\"\n",
            ),
            (
                cargo,
                "[dependencies]\nanyhow = \"1\"\nserde = \"1\"\nregex = \"1\"\n",
                &[("anyhow", 2), ("regex", 4)],
                &["anyhow", "regex"],
                "[dependencies]\nserde = \"1\"\n",
            ),
            (
                cargo,
                "[dependencies]\nregex = {\n  version = \"1\",\n}\nserde = \"1\"\n",
                &[("regex", 2), ("anyhow", 5), ("gone", 9)],
                &[],
                "[dependencies]\nregex = {\n  version = \"1\",\n}\nserde = \"1\"\n",
            ),
            (
                npm,
                "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\",\n    \"is-odd\": \"3.0.0\",\n    \"left-pad\": \"1.0.0\"\n  }\n}\n",
                &[("is-odd", 4), ("left-pad", 5)],
                &["is-odd", "left-pad"],
                "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n",
            ),
            (
                npm,
                "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\",\n    \"is-odd\": \"3.0.0\",\n    \"left-pad\": \"1.0.0\"\n  }\n}\n",
                &[("is-odd", 4)],
                &["is-odd"],
                "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\",\n    \"left-pad\": \"1.0.0\"\n  }\n}\n",
            ),
            (
                npm,
                "{\r\n  \"dependencies\": {\r\n    \"react\": \"18.0.0\",\r\n\r\n    \"left-pad\": \"1.0.0\"\r\n  }\r\n}\r\n",
                &[("left-pad", 5)],
                &["left-pad"],
                "{\r\n  \"dependencies\": {\r\n    \"react\": \"18.0.0\"\r\n\r\n  }\r\n}\r\n",
            ),
        ];
        for (ecosystem, before, found, want, after) in cases {
            let manifest = ecosystem.manifest_name();
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            fs::write(root.join(manifest), before).unwrap();
            let unused: Vec<Unused> = found
                .iter()
                .map(|&(name, line)| item(ecosystem, name, manifest, line))
                .collect();
            let removed = prune(root, &unused).unwrap().removed;
            let names: Vec<&str> = removed.iter().map(|gone| gone.name.as_str()).collect();
            assert_eq!(names, want, "{before}");
            assert_eq!(fs::read_to_string(root.join(manifest)).unwrap(), after);
            let kept: Vec<Unused> = found
                .iter()
                .filter(|(name, _)| want.contains(name))
                .map(|&(name, line)| item(ecosystem, name, manifest, line))
                .collect();
            let again = prune(root, &kept).unwrap();
            assert!(
                again.removed.is_empty() && again.refused.is_empty(),
                "{after}"
            );
            assert_eq!(fs::read_to_string(root.join(manifest)).unwrap(), after);
        }
    }

    #[test]
    fn a_maven_artifact_is_pruned_from_its_own_repository() {
        let install = |name: &str, artifacts: &str| {
            format!(
                "maven.install(\n    name = \"{name}\",\n    artifacts = [\n{artifacts}    ],\n)\n"
            )
        };
        let head = "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n";
        let guava = "        \"com.google.guava:guava:33.0.0\",\n";
        let testlib = "        \"com.google.guava:guava-testlib:33.0.0\",\n";
        let both = [testlib, guava].concat();
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let path = dir.path().join("MODULE.bazel");
        let unused = Unused {
            source: Source::Maven("tools".to_owned()),
            ..item(
                Ecosystem::Maven,
                "com.google.guava:guava",
                "MODULE.bazel",
                1,
            )
        };
        for (before, after) in [
            (
                [head, &install("app", &both), &install("tools", &both)].concat(),
                [head, &install("app", &both), &install("tools", testlib)].concat(),
            ),
            (
                [head, &install("app", &both), &install("tools", testlib)].concat(),
                [head, &install("app", &both), &install("tools", testlib)].concat(),
            ),
        ] {
            fs::write(&path, &before).unwrap();
            let pruned = prune(dir.path(), slice::from_ref(&unused)).unwrap();
            assert!(pruned.refused.is_empty(), "{pruned:?}");
            assert_eq!(fs::read_to_string(&path).unwrap(), after);
        }
    }

    #[test]
    fn a_refused_entry_is_named_at_its_line_after_the_other_removals() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let manifest = Ecosystem::Cargo.manifest_name();
        fs::write(
            dir.path().join(manifest),
            "[dependencies]\nanyhow = \"1\"\n\n[dependencies.big]\nversion = \"1\"\n",
        )
        .unwrap();
        let found = [("anyhow", 2), ("big", 4)]
            .map(|(name, line)| item(Ecosystem::Cargo, name, manifest, line));
        let pruned = prune(dir.path(), &found).unwrap();
        let refused: Vec<(&str, usize)> = pruned
            .refused
            .iter()
            .map(|kept| (kept.name.as_str(), kept.line))
            .collect();
        assert_eq!(refused, [("big", 3)]);
    }
}
