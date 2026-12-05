//! Finds the runfiles a launched program reads beside itself.

use crate::schema::Runfiles;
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

fn manifest_env(manifest: PathBuf) -> (OsString, OsString) {
    (
        OsString::from("RUNFILES_MANIFEST_FILE"),
        manifest.into_os_string(),
    )
}

/// The environment that points an absolute `program` at the runfiles `mode` names, the same on every host.
///
/// A manifest beside the program wins over a tree, so a manifest-only Windows layout reads its manifest in either mode.
#[inline]
#[must_use]
pub fn runfiles_env(mode: Runfiles, program: &Path) -> Vec<(OsString, OsString)> {
    let found = match mode {
        Runfiles::None => None,
        Runfiles::OwnIfPresent => manifest_beside(program).map(manifest_env),
        Runfiles::Own => Some(
            manifest_beside(program).map_or_else(
                || {
                    tree_beside(program).map_or_else(
                        || manifest_env(with_suffix(program, ".runfiles_manifest")),
                        |tree| (OsString::from("RUNFILES_DIR"), tree.into_os_string()),
                    )
                },
                manifest_env,
            ),
        ),
    };
    found.into_iter().collect()
}
