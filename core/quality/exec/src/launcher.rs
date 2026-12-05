//! Finds the runfiles a launched program reads beside itself.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn names_beside(program: &Path) -> Vec<PathBuf> {
    let mut names = vec![program.to_path_buf(), program.with_extension("")];
    if program.extension().is_none() {
        names.push(program.with_extension("exe"));
    }
    names
}

/// The runfiles manifest beside `program`, when one exists.
#[inline]
#[must_use]
pub fn manifest_beside(program: &Path) -> Option<PathBuf> {
    names_beside(program)
        .into_iter()
        .map(|name| with_suffix(&name, ".runfiles_manifest"))
        .find(|candidate| candidate.is_file())
}

fn tree_beside(program: &Path) -> Option<PathBuf> {
    names_beside(program)
        .into_iter()
        .map(|name| with_suffix(&name, ".runfiles"))
        .find(|candidate| candidate.is_dir())
}

/// The environment that points an absolute `program` at its own runfiles: the tree beside it when there is no manifest, else the manifest.
#[inline]
#[must_use]
pub fn own_runfiles_env(program: &Path) -> Vec<(OsString, OsString)> {
    if manifest_beside(program).is_none()
        && let Some(tree) = tree_beside(program)
    {
        return vec![(OsString::from("RUNFILES_DIR"), tree.into_os_string())];
    }
    let manifest = manifest_beside(program)
        .unwrap_or_else(|| with_suffix(program, ".runfiles_manifest"));
    vec![(
        OsString::from("RUNFILES_MANIFEST_FILE"),
        manifest.into_os_string(),
    )]
}
