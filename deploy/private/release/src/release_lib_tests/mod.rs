use std::fs;
use std::path::{Path, PathBuf};

mod candidate;
mod packages;
mod release;
mod renders;
mod sbom_verify;
mod signing;

fn scratch_dir() -> dx_test_scratch::TempDir {
    dx_test_scratch::tempdir("dx-release-lib-")
}

fn write_artifact(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, data).expect("write artifact");
    path
}
