use crate::schema::Runfiles;
use dx_path_resolve::runfiles::runfiles_dir_beside;
use dx_path_resolve::{manifest_beside, manifest_for};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn manifest_env(manifest: PathBuf) -> (OsString, OsString) {
    (
        OsString::from("RUNFILES_MANIFEST_FILE"),
        manifest.into_os_string(),
    )
}

#[inline]
#[must_use]
pub fn runfiles_env(mode: Runfiles, program: &Path) -> Vec<(OsString, OsString)> {
    let found = match mode {
        Runfiles::None => None,
        Runfiles::OwnIfPresent => manifest_beside(program).map(manifest_env),
        Runfiles::Own => Some(manifest_beside(program).map_or_else(
            || {
                runfiles_dir_beside(program).map_or_else(
                    || manifest_env(manifest_for(program)),
                    |tree| (OsString::from("RUNFILES_DIR"), tree.into_os_string()),
                )
            },
            manifest_env,
        )),
    };
    found.into_iter().collect()
}
