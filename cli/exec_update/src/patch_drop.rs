use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::DxError;
use dx_module_bazel::{ModuleError, ModuleFile};
use dx_process::Runner;
use dx_update::discover::Candidate;
use dx_update::patch_fix::{self, Patch};
use std::fs;
use std::path::Path;

const MODULE: &str = "MODULE.bazel";

#[derive(Debug, Default)]
pub(crate) struct PatchDrops {
    fixed: BTreeMap<(String, String), Vec<Patch>>,
    patched: BTreeSet<(String, String)>,
}

fn key(candidate: &Candidate) -> (String, String) {
    (candidate.set.clone(), candidate.package.clone())
}

impl PatchDrops {
    pub(crate) fn drop_fixed(&self, root: &Path, candidate: &Candidate) -> Result<(), DxError> {
        for patch in self.fixed.get(&key(candidate)).into_iter().flatten() {
            let file = root.join(&patch.path);
            fs::remove_file(&file).map_err(|error| {
                DxError::from_io(format!("cannot delete {}", patch.path), &error)
            })?;
            edit(root, MODULE, |text| patch_fix::drop_patch(text, patch))?;
            let build = format!("{}/BUILD.bazel", patch.package());
            edit(root, &build, |text| patch_fix::drop_export(text, patch))?;
            edit(root, patch_fix::README, |text| {
                Ok(patch_fix::drop_readme_row(text, patch))
            })?;
            let module = fs::read_to_string(root.join(MODULE))
                .map_err(|error| DxError::from_io(format!("cannot read {MODULE}"), &error))?;
            let unpatched =
                !patch_fix::overrides_with_patches(&parse(&module)?).contains_key(&patch.module);
            if unpatched {
                edit(root, patch_fix::USERS, |text| {
                    Ok(patch_fix::drop_users_module(text, &patch.module))
                })?;
            }
        }
        Ok(())
    }

    pub(crate) fn patched(&self, candidate: &Candidate) -> bool {
        self.patched.contains(&key(candidate))
    }

    pub(crate) fn urgent(&self, candidate: &Candidate) -> bool {
        self.fixed.contains_key(&key(candidate))
    }
}

fn edit(
    root: &Path,
    rel: &str,
    change: impl FnOnce(&str) -> Result<String, ModuleError>,
) -> Result<(), DxError> {
    let path = root.join(rel);
    let text = fs::read_to_string(&path)
        .map_err(|error| DxError::from_io(format!("cannot read {rel}"), &error))?;
    let text_owned = change(&text).map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
    dx_atomic_fs::write_atomic(&path, text_owned.as_bytes())
        .map_err(|error| DxError::failure(format!("cannot write {rel}: {error}")))
}

fn root_module(workspace: &Path) -> Result<Option<ModuleFile>, DxError> {
    if !workspace.join(patch_fix::UPSTREAM_SCRIPT).is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(workspace.join(MODULE))
        .map_err(|error| DxError::from_io(format!("cannot read {MODULE}"), &error))?;
    parse(&text).map(Some)
}

fn parse(text: &str) -> Result<ModuleFile, DxError> {
    ModuleFile::parse(text).map_err(|error| DxError::failure(format!("{MODULE}: {error}")))
}

pub(crate) fn find(
    runner: &dyn Runner,
    workspace: &Path,
    temp: &Path,
    candidates: &[&Candidate],
) -> (PatchDrops, Result<(), DxError>) {
    let mut drops = PatchDrops::default();
    let module = match root_module(workspace) {
        Ok(Some(module)) => module,
        Ok(None) => return (drops, Ok(())),
        Err(error) => return (drops, Err(error)),
    };
    let overrides = patch_fix::overrides_with_patches(&module);
    let patched: Vec<(&Candidate, &Vec<Patch>)> = candidates
        .iter()
        .filter_map(|candidate| Some((*candidate, overrides.get(&candidate.package)?)))
        .collect();
    drops.patched = patched
        .iter()
        .map(|candidate_row| {
            let (candidate, _) = *candidate_row;
            key(candidate)
        })
        .collect();
    let paths: Vec<String> = patched
        .iter()
        .flat_map(|patches_row| {
            let (_, patches) = *patches_row;
            patches.iter().map(|patch| patch.path.clone())
        })
        .collect();
    if paths.is_empty() {
        return (drops, Ok(()));
    }
    let released = match released_patches(runner, workspace, temp, &paths) {
        Ok(released) => released,
        Err(error) => return (drops, Err(error)),
    };
    for (candidate, patches) in patched {
        let fixed: Vec<Patch> = patches
            .iter()
            .filter(|patch| {
                released
                    .get(&patch.path)
                    .is_some_and(|tags| patch_fix::fixed_in(tags, &candidate.latest))
            })
            .cloned()
            .collect();
        if !fixed.is_empty() {
            let _unused1 = drops.fixed.insert(key(candidate), fixed);
        }
    }
    (drops, Ok(()))
}

/// The `released_in_bumps` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn released_in_bumps(
    runner: &dyn Runner,
    workspace: &Path,
    temp: &Path,
    base_module: &str,
) -> Result<Vec<(Patch, String)>, DxError> {
    let Some(module) = root_module(workspace)? else {
        return Ok(Vec::new());
    };
    let before = patch_fix::override_versions(&parse(base_module)?);
    let now = patch_fix::override_versions(&module);
    let bumped: Vec<(Patch, String)> = patch_fix::overrides_with_patches(&module)
        .into_iter()
        .filter_map(|(name, patches)| {
            let version = now.get(&name)?;
            (before.get(&name) != Some(version)).then(|| {
                patches
                    .into_iter()
                    .map(|patch| (patch, version.clone()))
                    .collect::<Vec<_>>()
            })
        })
        .flatten()
        .collect();
    if bumped.is_empty() {
        return Ok(bumped);
    }
    let paths: Vec<String> = bumped
        .iter()
        .map(|patch_row| {
            let (ref patch, _) = *patch_row;
            patch.path.clone()
        })
        .collect();
    let released = released_patches(runner, workspace, temp, &paths)?;
    Ok(bumped
        .into_iter()
        .filter(|patch_row| {
            let (ref patch, ref version) = *patch_row;
            released
                .get(&patch.path)
                .is_some_and(|tags| patch_fix::fixed_in(tags, version))
        })
        .collect())
}

fn released_patches(
    runner: &dyn Runner,
    workspace: &Path,
    temp: &Path,
    paths: &[String],
) -> Result<BTreeMap<String, Vec<String>>, DxError> {
    let target = patch_fix::UPSTREAM_TARGET;
    let dir = tempfile::Builder::new()
        .prefix("dx-patch-upstream-")
        .tempdir_in(temp)
        .map_err(|error| {
            DxError::from_io(format!("cannot make a directory for {target}"), &error)
        })?;
    let file = dir.path().join("released.json");
    let mut argv = dx_process::BazelHead::default().argv("run");
    argv.extend(["--noshow_progress", target, "--", "--released"].map(str::to_owned));
    argv.push(file.display().to_string());
    argv.extend(paths.iter().cloned());
    let status = runner
        .run(&argv, workspace, &[])
        .map_err(|error| DxError::from_io(format!("cannot run {target}"), &error))?;
    if status.code != Some(0_i32) {
        let how = status
            .code
            .map_or_else(|| "on a signal".to_owned(), |code| code.to_string());
        return Err(DxError::failure(format!("{target} exited {how}")));
    }
    let text = fs::read_to_string(&file)
        .map_err(|error| DxError::from_io(format!("{target} wrote no result"), &error))?;
    patch_fix::parse_released(&text).map_err(DxError::failure)
}

#[cfg(test)]
#[cfg(unix)]
#[path = "patch_drop_tests.rs"]
pub(crate) mod tests;
