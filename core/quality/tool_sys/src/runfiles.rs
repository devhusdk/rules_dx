use std::path::{Path, PathBuf};

#[must_use]
#[inline]
pub fn manifest_beside(binary: &Path) -> Option<PathBuf> {
    names_beside(binary)
        .into_iter()
        .map(|name| with_suffix(&name, ".runfiles_manifest"))
        .find(|candidate| candidate.is_file())
}

#[must_use]
#[inline]
pub fn manifest_for(binary: &Path) -> PathBuf {
    manifest_beside(binary).unwrap_or_else(|| with_suffix(binary, ".runfiles_manifest"))
}

#[must_use]
#[inline]
pub fn runfiles_dir_beside(binary: &Path) -> Option<PathBuf> {
    names_beside(binary)
        .into_iter()
        .map(|name| with_suffix(&name, ".runfiles"))
        .find(|candidate| candidate.is_dir())
}

#[must_use]
#[inline]
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn names_beside(binary: &Path) -> Vec<PathBuf> {
    let mut names = vec![binary.to_path_buf(), binary.with_extension("")];
    if binary.extension().is_none() {
        names.push(binary.with_extension("exe"));
    }
    names
}
