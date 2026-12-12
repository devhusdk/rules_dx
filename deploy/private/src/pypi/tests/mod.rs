use crate::archive::zip_archive;
use core::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

mod api_check;
mod auth;
mod upload;
mod wheel;
mod wheelhouse;

pub(super) fn wheel_bytes(files: &[&str]) -> Vec<u8> {
    wheel_bytes_with(files, None)
}

pub(super) fn wheel_bytes_with(files: &[&str], wheel_file: Option<&str>) -> Vec<u8> {
    let mut record = String::from("pkg-1.0.dist-info/RECORD,,\n");
    for file in files {
        writeln!(record, "{file},sha256=x,1").unwrap_or_default();
    }
    let mut members = vec![("pkg-1.0.dist-info/RECORD", record.as_bytes(), 0o644)];
    if let Some(wheel_file_next) = wheel_file {
        members.push(("pkg-1.0.dist-info/WHEEL", wheel_file_next.as_bytes(), 0o644));
    }
    zip_archive(&members).expect("zip")
}

pub(super) fn upload_fixture(dir: &Path, sdist_name: &str) -> (PathBuf, PathBuf) {
    let wheel = dir.join("pkg-1.0-py3-none-any.whl");
    fs::write(&wheel, wheel_bytes(&[])).expect("wheel");
    let sdist = dir.join(sdist_name);
    fs::write(&sdist, b"s").expect("sdist");
    (wheel, sdist)
}
