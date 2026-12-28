use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::OnceCell;
use std::fs;
use std::path::Path;

use dx_depcheck::{DepcheckError, depcheck_failed};
use dx_ecosystems::{Ecosystem, Language, set_folder};
use dx_error::{DxError, Location};
use dx_lockfiles::pnpm::{self, Absence, Dependency, Lock};

use crate::dependency_sets::{DependencySet, Registry, locked_members};

#[derive(Debug, Eq, PartialEq)]
pub struct StalePnpmLock {
    pub dir: String,
    pub lock: String,
    pub missing: BTreeSet<String>,
}

#[derive(Debug)]
pub struct PnpmProjects<'set> {
    manifests: &'set [String],
    names: OnceCell<Result<BTreeSet<String>, DxError>>,
    workspace: &'set Path,
}

impl<'set> PnpmProjects<'set> {
    #[inline]
    #[must_use]
    pub const fn new(workspace: &'set Path, manifests: &'set [String]) -> Self {
        Self {
            manifests,
            names: OnceCell::new(),
            workspace,
        }
    }

    #[inline]
    pub fn names(&self) -> Result<&BTreeSet<String>, DxError> {
        self.names
            .get_or_init(|| {
                let mut names = BTreeSet::new();
                for manifest in self.manifests {
                    let project = self.manifest(manifest)?;
                    if let Some(name) = project.get("name").and_then(serde_json::Value::as_str) {
                        let _new = names.insert(name.to_owned());
                    }
                }
                Ok(names)
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    #[inline]
    pub fn manifest(&self, manifest: &str) -> Result<serde_json::Value, DxError> {
        let unreadable = |error| depcheck_failed(manifest, None, error);
        let text = dx_conflict::read_to_string(self.workspace.join(manifest))
            .map_err(|error| unreadable(DepcheckError::ManifestIo(error)))?;
        serde_json::from_str(&text).map_err(|error| unreadable(DepcheckError::ManifestJson(error)))
    }

    #[inline]
    pub fn absent(
        &self,
        path: &str,
        lock: &Lock,
        manifest: &str,
        locked: &[Dependency],
    ) -> Result<Vec<(String, Absence)>, DxError> {
        let missing: Vec<String> =
            dx_depcheck::declared(Language::Js, &self.workspace.join(manifest))
                .map_err(|error| depcheck_failed(manifest, None, error))?
                .into_iter()
                .map(|dep| dep.hub)
                .filter(|name| locked.iter().all(|entry| entry.name != *name))
                .collect();
        if missing.is_empty() {
            return Ok(Vec::new());
        }
        let project = self.manifest(manifest)?;
        let is_dir = |target: &str| {
            [set_folder(manifest), set_folder(path)]
                .iter()
                .map(|base| below(base, target))
                .any(|dir| self.manifests.iter().any(|other| set_folder(other) == dir))
        };
        let names = self.names()?;
        Ok(missing
            .into_iter()
            .map(|name| {
                let absence = lock.omissions.absence(&project, &name, names, &is_dir);
                (name, absence)
            })
            .collect())
    }
}

#[inline]
#[must_use]
pub fn pnpm_importers<'lock>(
    lock: &'lock Lock,
    root: &str,
) -> BTreeMap<String, &'lock [Dependency]> {
    lock.importers
        .iter()
        .map(|(key, entries)| (below(root, key), entries.as_slice()))
        .collect()
}

#[inline]
pub fn read_pnpm_lock(workspace: &Path, path: &str) -> Result<Lock, DxError> {
    let located = |error: DxError| error.with_location(Some(Location::new(path)));
    let text = dx_conflict::read_to_string(workspace.join(path)).map_err(|error| {
        let message = format!("read {path}: {error}");
        located(DxError::from_io(message, &error))
    })?;
    pnpm::lock(&text)
        .map_err(|error| pnpm_lock_unusable(path, &error))?
        .ok_or_else(|| located(DxError::failure(format!("read {path}: the file is empty"))))
}

#[inline]
#[must_use]
pub fn pnpm_lock_unusable(path: &str, error: &dx_lockfiles::Error) -> DxError {
    DxError::failure(format!("read {path}: {error}"))
        .with_location(Some(Location::new(path).with_line(error.line())))
}

fn below(root: &str, key: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in root.split('/').chain(key.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = parts.pop();
            }
            name => parts.push(name),
        }
    }
    parts.join("/")
}

#[inline]
pub fn stale_pnpm_locks(
    workspace: &Path,
    registry: &Registry,
) -> Result<Vec<StalePnpmLock>, DxError> {
    let mut stale = Vec::new();
    for set in &registry.sets {
        if set.ecosystem == Ecosystem::Npm
            && let Some(found) = stale_lock(workspace, set)?
        {
            stale.push(found);
        }
    }
    Ok(stale)
}

fn stale_lock(workspace: &Path, set: &DependencySet) -> Result<Option<StalePnpmLock>, DxError> {
    let Some(path) = set
        .locks
        .first()
        .filter(|path| fs::metadata(workspace.join(path)).is_ok_and(|meta| meta.len() > 0))
    else {
        return Ok(None);
    };
    let lock = read_pnpm_lock(workspace, path)?;
    let mut manifests = set.manifests.clone();
    manifests.extend(locked_members(workspace, set).map_err(|error| DxError::from(&error))?);
    manifests.retain(|manifest| workspace.join(manifest).is_file());
    manifests.sort();
    manifests.dedup();
    let projects = PnpmProjects::new(workspace, &manifests);
    let importers = pnpm_importers(&lock, set_folder(path));
    let mut missing = BTreeSet::new();
    for manifest in &manifests {
        let locked = importers
            .get(set_folder(manifest))
            .copied()
            .unwrap_or_default();
        missing.extend(
            projects
                .absent(path, &lock, manifest, locked)?
                .into_iter()
                .filter(|&(_, absence)| absence == Absence::Unexplained)
                .map(|(name, _)| name),
        );
    }
    Ok((!missing.is_empty()).then(|| StalePnpmLock {
        dir: set_folder(path).to_owned(),
        lock: path.clone(),
        missing,
    }))
}

#[cfg(test)]
mod tests {
    use super::{StalePnpmLock, below, stale_pnpm_locks};
    use crate::dependency_sets::load;
    use dx_error::Location;
    use dx_test_scratch::{tempdir, write};

    const MODULE: &str = "module(name = \"app\")\nnpm = use_extension(\"@rules_dx//javascript:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//web:pnpm-lock.yaml\")\nuse_repo(npm, \"npm\")\n";

    fn stale(files: &[(&str, &str)]) -> Result<Vec<StalePnpmLock>, dx_error::DxError> {
        let dir = tempdir("pnpm_locks");
        write(dir.path(), "MODULE.bazel", MODULE).expect("write");
        for (rel, text) in files {
            write(dir.path(), rel, text).expect("write");
        }
        let registry = load(dir.path()).expect("load").expect("sets");
        stale_pnpm_locks(dir.path(), &registry)
    }

    #[test]
    fn a_lock_without_a_declared_package_is_stale() {
        let root =
            "importers:\n  .:\n    dependencies:\n      a: {specifier: ^1.0.0, version: 1.0.0}\n";
        let member = "  ui:\n    devDependencies:\n      b: {specifier: ^1.0.0, version: 1.0.0}\n";
        let packages = "packages:\n  a@1.0.0: {}\n  b@1.0.0: {}\n";
        let only_a = "{\"dependencies\": {\"a\": \"^1.0.0\"}}";
        let both =
            "{\"dependencies\": {\"a\": \"^1.0.0\"}, \"devDependencies\": {\"b\": \"^1.0.0\"}}";
        let peer =
            "{\"dependencies\": {\"a\": \"^1.0.0\"}, \"peerDependencies\": {\"b\": \"^1.0.0\"}}";
        for (settings, manifest, ui, missing) in [
            ("", only_a, "{\"devDependencies\": {\"b\": \"1\"}}", vec![]),
            ("", both, "{}", vec!["b"]),
            ("", peer, "{}", vec![]),
            ("", only_a, "{\"dependencies\": {\"c\": \"1\"}}", vec!["c"]),
            ("overrides: {b: '-'}\n", both, "{}", vec![]),
            ("pnpmfileChecksum: sha256-a\n", both, "{}", vec![]),
        ] {
            let lock = format!("lockfileVersion: '9.0'\n{settings}{root}{member}{packages}");
            let found = stale(&[
                ("web/package.json", manifest),
                ("web/ui/package.json", ui),
                ("web/pnpm-lock.yaml", &lock),
            ]);
            let want: Vec<StalePnpmLock> = (!missing.is_empty())
                .then(|| StalePnpmLock {
                    dir: "web".to_owned(),
                    lock: "web/pnpm-lock.yaml".to_owned(),
                    missing: missing.iter().map(|&name| name.to_owned()).collect(),
                })
                .into_iter()
                .collect();
            assert_eq!(found, Ok(want), "{settings}{manifest}{ui}");
        }
    }

    #[test]
    fn a_missing_or_empty_lock_is_not_stale_and_a_broken_one_is_an_error() {
        let manifest = ("web/package.json", "{\"dependencies\": {\"a\": \"1\"}}");
        assert_eq!(stale(&[manifest]), Ok(Vec::new()));
        assert_eq!(
            stale(&[manifest, ("web/pnpm-lock.yaml", "")]),
            Ok(Vec::new())
        );
        let error =
            stale(&[manifest, ("web/pnpm-lock.yaml", "importers: [\n")]).expect_err("broken");
        assert_eq!(
            error.location().map(Location::file),
            Some("web/pnpm-lock.yaml")
        );
    }

    #[test]
    fn an_importer_is_found_from_the_folder_of_the_lock() {
        for (root, key, dir) in [
            ("", ".", ""),
            ("", "web", "web"),
            ("js", ".", "js"),
            ("js", "packages/ui", "js/packages/ui"),
            ("js/app", "../lib", "js/lib"),
        ] {
            assert_eq!(below(root, key), dir, "{root:?} {key:?}");
        }
    }
}
