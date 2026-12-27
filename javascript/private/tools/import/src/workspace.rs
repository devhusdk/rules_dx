use alloc::collections::{BTreeMap, BTreeSet};
use dx_atomic_fs::path_io;
use dx_lock::Error;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::Serialize as _;
use serde_json::Serializer;
use serde_json::ser::PrettyFormatter;
use std::fs;
use std::path::Path;
use yaml_serde::{Mapping, Value};

pub(crate) const PACKAGE_JSON: &str = "package.json";

const NO_MANIFEST: &str = "{\n  \"private\": true\n}\n";
const MOVED: [&str; 7] = [
    "catalog",
    "catalogs",
    "overrides",
    "patchedDependencies",
    "resolutions",
    "trustedDependencies",
    "workspaces",
];
const SKIPPED: [&str; 3] = [".git", "bower_components", "node_modules"];
const SECTIONS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
];

#[derive(Debug)]
pub(crate) struct Manifest {
    pub(crate) dir: String,
    pub(crate) text: String,
    pub(crate) value: Mapping,
}

#[derive(Debug)]
pub(crate) struct Workspace {
    pub(crate) members: BTreeMap<String, Manifest>,
    pub(crate) packages: Vec<String>,
}
#[must_use]
pub(crate) fn join(dir: &str, name: &str) -> String {
    match (dir, name) {
        ("", _) => name.to_owned(),
        (_, ".") => dir.to_owned(),
        _ => format!("{dir}/{name}"),
    }
}
pub(crate) fn read_optional(root: &Path, rel: &str) -> Result<Option<String>, Error> {
    let text = path_io::read_to_string_if_exists(&root.join(rel))
        .map_err(|error| Error::new(error.to_string()))?;
    Ok(text.map(|text| match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    }))
}

impl Manifest {
    pub(crate) fn dependencies(&self) -> impl Iterator<Item = (&str, &str)> {
        SECTIONS
            .iter()
            .filter_map(|section| self.value.get(section)?.as_mapping())
            .flatten()
            .filter_map(|(name, range)| Some((name.as_str()?, range.as_str()?)))
    }

    fn parse(dir: &str, text: String) -> Result<Self, Error> {
        let value = serde_json::from_str(&text)
            .map_err(|error| Error::new(format!("{}: {error}", join(dir, PACKAGE_JSON))))?;
        Ok(Self {
            dir: dir.to_owned(),
            text,
            value,
        })
    }
    #[must_use]
    pub(crate) fn path(&self) -> String {
        join(&self.dir, PACKAGE_JSON)
    }
    pub(crate) fn read(root: &Path, dir: &str) -> Result<Option<Self>, Error> {
        read_optional(root, &join(dir, PACKAGE_JSON))?
            .map(|text| Self::parse(dir, text))
            .transpose()
    }

    fn workspaces(&self) -> Vec<String> {
        let listed = match self.value.get("workspaces") {
            Some(Value::Mapping(named)) => named.get("packages"),
            other => other,
        };
        listed
            .and_then(Value::as_sequence)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|pattern| {
                let (not, path) = pattern
                    .strip_prefix('!')
                    .map_or(("", pattern), |path| ("!", path));
                let path = path.trim_start_matches("./").trim_end_matches('/');
                format!("{not}{}", join(&self.dir, path))
            })
            .collect()
    }
}
pub(crate) fn for_pnpm(manifest: &Manifest) -> Result<String, Error> {
    let mut value = manifest.value.clone();
    for key in MOVED {
        let _moved = value.shift_remove(key);
    }
    let is_other_tool = value
        .get("packageManager")
        .and_then(Value::as_str)
        .is_some_and(|tool| !tool.starts_with("pnpm@"));
    if is_other_tool {
        let _moved = value.shift_remove("packageManager");
    }
    if value == manifest.value {
        return Ok(manifest.text.clone());
    }
    let indent: String = manifest
        .text
        .lines()
        .nth(1)
        .unwrap_or("  ")
        .chars()
        .take_while(|character| character.is_whitespace())
        .collect();
    let mut bytes = Vec::new();
    let formatter = PrettyFormatter::with_indent(indent.as_bytes());
    value
        .serialize(&mut Serializer::with_formatter(&mut bytes, formatter))
        .map_err(|error| Error::new(format!("{}: {error}", manifest.path())))?;
    if manifest.text.ends_with('\n') {
        bytes.push(b'\n');
    }
    String::from_utf8(bytes).map_err(|error| Error::new(error.to_string()))
}

fn folders(root: &Path) -> Result<Vec<String>, Error> {
    let mut found = Vec::new();
    let mut open = vec![String::new()];
    while let Some(dir) = open.pop() {
        let failed = |error| Error::new(format!("could not list {dir}: {error}"));
        for entry in fs::read_dir(root.join(&dir)).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if name == PACKAGE_JSON {
                found.push(dir.clone());
            } else if entry.file_type().map_err(failed)?.is_dir() && !SKIPPED.contains(&name) {
                open.push(join(&dir, name));
            }
        }
    }
    found.sort_unstable();
    Ok(found)
}

fn matcher<'a>(patterns: impl Iterator<Item = &'a str>) -> Result<GlobSet, Error> {
    let mut set = GlobSetBuilder::new();
    for pattern in patterns {
        let glob = GlobBuilder::new(pattern)
            .literal_separator(true)
            .build()
            .map_err(|error| Error::new(format!("workspace {pattern}: {error}")))?;
        let _set = set.add(glob);
    }
    set.build().map_err(|error| Error::new(error.to_string()))
}

fn matched<'a>(folders: &'a [String], packages: &[String]) -> Result<Vec<&'a String>, Error> {
    let listed = matcher(
        packages
            .iter()
            .map(String::as_str)
            .filter(|pattern| !pattern.starts_with('!')),
    )?;
    let left_out = matcher(
        packages
            .iter()
            .filter_map(|pattern| pattern.strip_prefix('!')),
    )?;
    Ok(folders
        .iter()
        .filter(|dir| listed.is_match(dir) && !left_out.is_match(dir))
        .collect())
}

impl Workspace {
    pub(crate) fn read(root: &Path, projects: &BTreeSet<String>) -> Result<Self, Error> {
        let folders = folders(root)?;
        let mut packages = vec![".".to_owned()];
        packages.extend(projects.iter().filter(|dir| !dir.is_empty()).cloned());
        let mut members = BTreeMap::new();
        let mut open: Vec<String> = projects.iter().rev().cloned().collect();
        while let Some(dir) = open.pop() {
            if members.contains_key(&dir) {
                continue;
            }
            let manifest = Manifest::read(root, &dir)?.ok_or_else(|| {
                Error::new(format!("{} does not exist", join(&dir, PACKAGE_JSON)))
            })?;
            let known = packages.len();
            for pattern in manifest.workspaces() {
                if !packages.contains(&pattern) {
                    packages.push(pattern);
                }
            }
            if packages.len() > known {
                open.extend(matched(&folders, &packages)?.into_iter().rev().cloned());
            }
            let _new = members.insert(dir, manifest);
        }
        if !members.contains_key("") {
            let manifest = match Manifest::read(root, "")? {
                Some(manifest) => manifest,
                None => Manifest::parse("", NO_MANIFEST.to_owned())?,
            };
            let _new = members.insert(String::new(), manifest);
        }
        let kept: BTreeSet<&String> = matched(&folders, &packages)?.into_iter().collect();
        members.retain(|dir, _| projects.contains(dir) || dir.is_empty() || kept.contains(dir));
        Ok(Self { members, packages })
    }
}

#[cfg(test)]
mod tests {
    use super::{Manifest, Workspace, for_pnpm};
    use dx_test_scratch::{tempdir, write_file};

    fn workspace(files: &[(&str, &str)], projects: &[&str]) -> Result<Workspace, String> {
        let dir = tempdir("javascript-import-workspace-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let projects = projects.iter().map(|&project| project.to_owned()).collect();
        Workspace::read(dir.path(), &projects).map_err(|error| error.to_string())
    }

    #[test]
    fn every_project_and_its_workspaces_join_one_workspace() {
        let found = workspace(
            &[
                (
                    "package.json",
                    r#"{"workspaces": ["./packages/*/", "!packages/skip"]}"#,
                ),
                ("packages/a/package.json", r#"{"workspaces": ["deep/**"]}"#),
                ("packages/a/deep/x/y/package.json", "{}"),
                ("packages/a/node_modules/m/package.json", "{}"),
                ("packages/skip/package.json", "{}"),
                ("packages/a/other/package.json", "{}"),
                (
                    "web/package.json",
                    "\u{feff}{\"workspaces\": {\"packages\": [\"lib\"], \"nohoist\": []}}",
                ),
                ("web/lib/package.json", "{}"),
            ],
            &["", "web"],
        )
        .unwrap();
        assert_eq!(
            found.packages,
            [
                ".",
                "web",
                "packages/*",
                "!packages/skip",
                "packages/a/deep/**",
                "web/lib"
            ]
        );
        assert_eq!(
            found.members.keys().collect::<Vec<_>>(),
            ["", "packages/a", "packages/a/deep/x/y", "web", "web/lib"]
        );
    }

    #[test]
    fn a_nested_project_gets_a_root_and_a_lock_without_a_manifest_is_an_error() {
        let found = workspace(&[("web/package.json", "{}")], &["web"]).unwrap();
        assert_eq!(found.packages, [".", "web"]);
        assert_eq!(found.members[""].text, "{\n  \"private\": true\n}\n");
        for (files, reason) in [
            (&[][..], "web/package.json does not exist"),
            (
                &[("web/package.json", "{")],
                "web/package.json: EOF while parsing",
            ),
        ] {
            let error = workspace(files, &["web"]).unwrap_err();
            assert!(error.starts_with(reason), "{error}");
        }
    }

    #[test]
    fn the_root_manifest_loses_only_what_pnpm_reads_elsewhere() {
        for (text, want) in [
            (
                "{\n\t\"name\": \"z\",\n\t\"workspaces\": [\"a\"],\n\t\"dependencies\": {\n\t\t\"b\": \"1\",\n\t\t\"a\": \"1\"\n\t},\n\t\"resolutions\": {},\n\t\"catalog\": {},\n\t\"trustedDependencies\": [],\n\t\"patchedDependencies\": {},\n\t\"packageManager\": \"yarn@4.9.2\",\n\t\"private\": true\n}\n",
                "{\n\t\"name\": \"z\",\n\t\"dependencies\": {\n\t\t\"b\": \"1\",\n\t\t\"a\": \"1\"\n\t},\n\t\"private\": true\n}\n",
            ),
            (
                "{ \"packageManager\": \"pnpm@10.0.0\", \"a\": 1 }",
                "{ \"packageManager\": \"pnpm@10.0.0\", \"a\": 1 }",
            ),
        ] {
            let manifest = Manifest::parse("", text.to_owned()).unwrap();
            assert_eq!(for_pnpm(&manifest).unwrap(), want);
        }
    }
}
