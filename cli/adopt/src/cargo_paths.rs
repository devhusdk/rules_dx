use alloc::collections::BTreeSet;
use core::iter;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use dx_atomic_fs::path_io::if_exists;

use crate::AdoptError;
use crate::module_pin::{list_error, read_error, toml_table};

const MANIFEST: &str = "Cargo.toml";
const VENDORED: &str = ".cargo-checksum.json";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathCrate {
    pub dir: PathBuf,
    pub license: Option<String>,
    pub name: String,
}

pub(crate) struct DeclaredPath<'table> {
    pub is_inherited: bool,
    pub path: &'table str,
}

fn path_of(dependency: &toml::Value) -> Option<&str> {
    dependency.get("path")?.as_str()
}

fn inherited_dependencies(root: Option<&toml::Table>) -> Option<&toml::Value> {
    root?.get("workspace")?.get("dependencies")
}

fn dependency_entries(
    table: &toml::Table,
    with_dev: bool,
) -> impl Iterator<Item = (&String, &toml::Value)> {
    let targets = table
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(toml::Table::values)
        .filter_map(toml::Value::as_table);
    let dev: &[&str] = if with_dev {
        &["dev-dependencies", "dev_dependencies"]
    } else {
        &[]
    };
    let kinds: Vec<&str> = ["dependencies", "build-dependencies", "build_dependencies"]
        .into_iter()
        .chain(dev.iter().copied())
        .collect();
    iter::once(table)
        .chain(targets)
        .flat_map(move |owner| {
            kinds
                .clone()
                .into_iter()
                .filter_map(|kind| owner.get(kind)?.as_table())
        })
        .flatten()
}

fn resolved<'table>(
    name: &str,
    dependency: &'table toml::Value,
    inherited: Option<&'table toml::Value>,
) -> Option<(bool, &'table toml::Value)> {
    let is_inherited = dependency.get("workspace").and_then(toml::Value::as_bool) == Some(true);
    let declared = if is_inherited {
        inherited?.get(name)?
    } else {
        dependency
    };
    Some((is_inherited, declared))
}

pub(crate) fn declared_paths<'table>(
    table: &'table toml::Table,
    root: Option<&'table toml::Table>,
    with_dev: bool,
) -> Vec<DeclaredPath<'table>> {
    let inherited = inherited_dependencies(root);
    dependency_entries(table, with_dev)
        .filter_map(|(name, dependency)| {
            let (is_inherited, declared) = resolved(name, dependency, inherited)?;
            Some(DeclaredPath {
                is_inherited,
                path: path_of(declared)?,
            })
        })
        .collect()
}

pub(crate) struct Declared<'table> {
    pub is_optional: bool,
    pub name: &'table str,
    pub requirement: Option<&'table str>,
}

pub(crate) fn declared_dependencies<'table>(
    table: &'table toml::Table,
    root: Option<&'table toml::Table>,
) -> Vec<Declared<'table>> {
    let inherited = inherited_dependencies(root);
    dependency_entries(table, true)
        .filter_map(|(key, dependency)| {
            let declared = resolved(key, dependency, inherited)?.1;
            Some(Declared {
                is_optional: dependency.get("optional").and_then(toml::Value::as_bool)
                    == Some(true),
                name: declared
                    .get("package")
                    .and_then(toml::Value::as_str)
                    .unwrap_or(key),
                requirement: declared
                    .as_str()
                    .or_else(|| declared.get("version")?.as_str()),
            })
        })
        .collect()
}

fn overriding_paths(table: &toml::Table) -> Vec<&str> {
    let patches = table
        .get("patch")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(toml::Table::values);
    patches
        .chain(table.get("replace"))
        .filter_map(toml::Value::as_table)
        .flat_map(toml::Table::values)
        .filter_map(path_of)
        .collect()
}

fn license_of(table: &toml::Table, root: Option<&toml::Table>) -> Option<String> {
    let declared = table.get("package")?.get("license")?;
    let is_inherited = declared.get("workspace").and_then(toml::Value::as_bool) == Some(true);
    let license = if is_inherited {
        root?.get("workspace")?.get("package")?.get("license")?
    } else {
        declared
    };
    let text = license.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn joined(dir: &Path, path: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in dir.join(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                let _has_parent = out.pop();
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => out.push(part),
        }
    }
    out
}

fn excludes(table: &toml::Table, home: &Path, dir: &Path) -> bool {
    let covers = |key: &str| {
        table
            .get("workspace")
            .and_then(|workspace| workspace.get(key))
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .any(|path| dir.starts_with(joined(home, path)))
    };
    covers("exclude") && !covers("members")
}

pub(crate) fn is_vendored(root: &Path, dir: &str) -> bool {
    Path::new(dir)
        .ancestors()
        .any(|parent| root.join(parent).join(VENDORED).exists())
}

struct Walk {
    root: PathBuf,
}

impl Walk {
    fn table(&self, dir: &Path) -> Result<Option<toml::Table>, AdoptError> {
        let path = dir.join(MANIFEST);
        let shown = dx_path::posix(path.strip_prefix(&self.root).unwrap_or(&path));
        let Some(text) =
            if_exists(fs::read_to_string(&path)).map_err(read_error(&self.root, &shown))?
        else {
            return Ok(None);
        };
        toml_table(&shown, &text).map(Some)
    }

    fn needed_table(&self, dir: &Path) -> Result<toml::Table, AdoptError> {
        self.table(dir)?.ok_or_else(|| {
            let path = dir.join(MANIFEST);
            let shown = dx_path::posix(path.strip_prefix(&self.root).unwrap_or(&path));
            read_error(&self.root, &shown)(io::Error::from(io::ErrorKind::NotFound))
        })
    }

    fn workspace_root(
        &self,
        dir: &Path,
        table: &toml::Table,
        top: Option<&Path>,
    ) -> Result<Option<(PathBuf, toml::Table)>, AdoptError> {
        if table.contains_key("workspace") {
            return Ok(Some((dir.to_path_buf(), table.clone())));
        }
        let named = table
            .get("package")
            .and_then(|package| package.get("workspace"))
            .and_then(toml::Value::as_str);
        if let Some(path) = named {
            let root = joined(dir, path);
            let found = self.needed_table(&root)?;
            return Ok(Some((root, found)));
        }
        let parents = dir
            .ancestors()
            .skip(1)
            .take_while(|parent| top.is_none_or(|limit| parent.starts_with(limit)));
        for parent in parents {
            if let Some(found) = self.table(parent)?
                && found.contains_key("workspace")
                && !excludes(&found, parent, dir)
            {
                return Ok(Some((parent.to_path_buf(), found)));
            }
        }
        Ok(None)
    }
}

pub(crate) fn cargo_workspace_above(
    workspace: &Path,
    dir: &str,
) -> Result<Option<String>, AdoptError> {
    let root = fs::canonicalize(workspace).map_err(list_error("."))?;
    let walk = Walk { root };
    let start = joined(&walk.root, dir);
    let table = walk.needed_table(&start)?;
    Ok(walk
        .workspace_root(&start, &table, Some(&walk.root))?
        .filter(|home| home.0 != start)
        .map(|(home, _)| {
            let path = home.join(MANIFEST);
            dx_path::posix(path.strip_prefix(&walk.root).unwrap_or(&path))
        }))
}

#[inline]
pub fn cargo_path_crates(
    workspace: &Path,
    manifests: &[String],
) -> Result<Vec<PathCrate>, AdoptError> {
    let root = fs::canonicalize(workspace).map_err(list_error("."))?;
    let walk = Walk { root };
    let mut open = Vec::new();
    for manifest in manifests {
        let parent = manifest.rsplit_once('/').map_or("", |(dir, _)| dir);
        let dir = joined(&walk.root, parent);
        let table = walk.needed_table(&dir)?;
        open.extend(
            overriding_paths(&table)
                .into_iter()
                .map(|path| joined(&dir, path)),
        );
        open.push(dir);
    }
    let mut seen = BTreeSet::new();
    let mut crates = Vec::new();
    while let Some(dir) = open.pop() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        let table = walk.needed_table(&dir)?;
        let real = fs::canonicalize(&dir).map_err(list_error(&dx_path::posix(&dir)))?;
        let is_inside = real.starts_with(&walk.root);
        let home = walk.workspace_root(&dir, &table, None)?;
        let home_table = home.as_ref().map(|found| &found.1);
        for declared in declared_paths(&table, home_table, is_inside) {
            let from = match home {
                Some((ref home_dir, _)) if declared.is_inherited => home_dir,
                _ => &dir,
            };
            open.push(joined(from, declared.path));
        }
        if let Some(name) = table
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
        {
            crates.push(PathCrate {
                dir: real,
                license: license_of(&table, home_table),
                name: name.to_owned(),
            });
        }
    }
    crates.sort_by(|left, right| (&left.name, &left.dir).cmp(&(&right.name, &right.dir)));
    Ok(crates)
}

#[cfg(test)]
mod tests {
    use super::{cargo_path_crates, cargo_workspace_above};
    use dx_test_scratch::{tempdir, write_file};
    use std::fs;
    use std::path::Path;

    fn found(root: &Path, manifests: &[&str]) -> Vec<(String, String)> {
        let base = fs::canonicalize(root).expect("canonical root");
        let listed: Vec<String> = manifests.iter().map(|rel| (*rel).to_owned()).collect();
        cargo_path_crates(&root.join("ws"), &listed)
            .expect("walks")
            .into_iter()
            .map(|found| {
                let dir = found.dir.strip_prefix(&base).expect("inside the scratch");
                (found.name, dx_path::posix(dir))
            })
            .collect()
    }

    #[test]
    fn every_kind_of_path_dependency_is_followed_outside_the_workspace() {
        let scratch = tempdir("cargo-paths-");
        let root = scratch.path();
        let package = |name: &str, rest: &str| format!("[package]\nname = \"{name}\"\n{rest}");
        for (rel, text) in [
            (
                "ws/Cargo.toml",
                "[workspace]\nmembers = [\"app\"]\n[workspace.dependencies]\nshared = { path = \"../shared\" }\n[patch.crates-io]\npatched = { path = \"../patched\" }\n[replace]\n\"old:1.0.0\" = { path = \"../old\" }\n".to_owned(),
            ),
            (
                "ws/app/Cargo.toml",
                package("app", "[dependencies]\nnear = { path = \"../near\" }\nshared.workspace = true\nserde = \"1\"\n[build-dependencies]\nbuilt = { path = \"../../built\" }\n[dev-dependencies]\ntried = { path = \"../../tried\" }\n[target.'cfg(unix)'.dependencies]\nrenamed = { package = \"unixy\", path = \"../../unixy\" }\n"),
            ),
            ("ws/near/Cargo.toml", package("near", "")),
            ("built/Cargo.toml", package("built", "")),
            ("tried/Cargo.toml", package("tried", "")),
            ("unixy/Cargo.toml", package("unixy", "")),
            ("patched/Cargo.toml", package("patched", "")),
            ("old/Cargo.toml", package("old", "")),
            (
                "shared/Cargo.toml",
                package("shared", "[dependencies]\ndeep = { path = \"deep\" }\n[dev-dependencies]\nunseen = { path = \"../unseen\" }\n"),
            ),
            ("shared/deep/Cargo.toml", package("deep", "")),
        ] {
            write_file(root, rel, &text);
        }
        let pair = |name: &str, dir: &str| (name.to_owned(), dir.to_owned());
        assert_eq!(
            found(root, &["Cargo.toml", "app/Cargo.toml"]),
            [
                pair("app", "ws/app"),
                pair("built", "built"),
                pair("deep", "shared/deep"),
                pair("near", "ws/near"),
                pair("old", "old"),
                pair("patched", "patched"),
                pair("shared", "shared"),
                pair("tried", "tried"),
                pair("unixy", "unixy"),
            ]
        );
    }

    #[test]
    fn a_crate_has_the_license_it_declares_or_inherits() {
        let scratch = tempdir("cargo-paths-");
        let root = scratch.path();
        for (rel, text) in [
            (
                "ws/Cargo.toml",
                "[package]\nname = \"app\"\n[dependencies]\nown = { path = \"../own\" }\nshared = { path = \"../other/shared\" }\nblank = { path = \"../blank\" }\n",
            ),
            (
                "own/Cargo.toml",
                "[package]\nname = \"own\"\nlicense = \"MIT\"\n",
            ),
            (
                "blank/Cargo.toml",
                "[package]\nname = \"blank\"\nlicense = \" \"\n",
            ),
            (
                "other/Cargo.toml",
                "[workspace]\nmembers = [\"shared\"]\n[workspace.package]\nlicense = \"ISC\"\n",
            ),
            (
                "other/shared/Cargo.toml",
                "[package]\nname = \"shared\"\nlicense.workspace = true\n",
            ),
        ] {
            write_file(root, rel, text);
        }
        let licenses: Vec<(String, Option<String>)> =
            cargo_path_crates(&root.join("ws"), &["Cargo.toml".to_owned()])
                .expect("walks")
                .into_iter()
                .map(|found| (found.name, found.license))
                .collect();
        assert_eq!(
            licenses,
            [
                ("app".to_owned(), None),
                ("blank".to_owned(), None),
                ("own".to_owned(), Some("MIT".to_owned())),
                ("shared".to_owned(), Some("ISC".to_owned())),
            ]
        );
    }

    #[test]
    fn an_excluded_crate_is_not_in_the_workspace_above_it() {
        let scratch = tempdir("cargo-paths-");
        let root = scratch.path();
        for (rel, text) in [
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"out/kept\"]\nexclude = [\"out\"]\n",
            ),
            ("in/Cargo.toml", "[package]\nname = \"in\"\n"),
            ("out/Cargo.toml", "[package]\nname = \"out\"\n"),
            ("out/kept/Cargo.toml", "[package]\nname = \"kept\"\n"),
            (
                "out/sent/Cargo.toml",
                "[package]\nname = \"sent\"\nworkspace = \"../..\"\n",
            ),
            ("own/Cargo.toml", "[workspace]\n"),
        ] {
            write_file(root, rel, text);
        }
        let above = |dir: &str| cargo_workspace_above(root, dir).expect("walks");
        let top = Some("Cargo.toml".to_owned());
        assert_eq!(above("in"), top);
        assert_eq!(above("out"), None);
        assert_eq!(above("out/kept"), top);
        assert_eq!(above("out/sent"), top);
        assert_eq!(above("own"), None);
    }

    #[test]
    fn a_workspace_above_the_repository_does_not_cover_its_crates() {
        let scratch = tempdir("cargo-paths-");
        let outer = scratch.path();
        for (rel, text) in [
            ("Cargo.toml", "[workspace]\n"),
            ("repo/Cargo.toml", "[package]\nname = \"top\"\n"),
            ("repo/app/Cargo.toml", "[package]\nname = \"app\"\n"),
        ] {
            write_file(outer, rel, text);
        }
        let above = |dir: &str| cargo_workspace_above(&outer.join("repo"), dir).expect("walks");
        assert_eq!(above(""), None);
        assert_eq!(above("app"), None);
    }

    #[test]
    fn a_path_dependency_without_a_manifest_is_an_error() {
        let scratch = tempdir("cargo-paths-");
        write_file(
            scratch.path(),
            "Cargo.toml",
            "[package]\nname = \"app\"\n[dependencies]\ngone = { path = \"gone\" }\n",
        );
        let error = cargo_path_crates(scratch.path(), &["Cargo.toml".to_owned()])
            .expect_err("a missing crate")
            .to_string();
        assert!(error.starts_with("read gone/Cargo.toml: "), "{error}");
    }
}
