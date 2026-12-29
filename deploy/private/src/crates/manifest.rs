use super::error::CratesError;
use super::manifest_name;
use super::vendor::crates_package_paths;
use crate::run::resolve_version;
use crate::stage::PackageFile;
use dx_atomic_fs::path_io;

fn manifest_identity(text: &str) -> (Option<String>, Option<String>) {
    let (mut name, mut version) = (None, None);
    let mut in_package = false;
    for line in text.lines() {
        let line_trimmed = line.trim();
        if line_trimmed.starts_with('[') {
            in_package = line_trimmed == "[package]";
            continue;
        }
        let Some((key, value)) = line_trimmed.split_once('=') else {
            continue;
        };
        let value_trimmed = value.split('#').next().unwrap_or("").trim();
        let plain = value_trimmed
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .map(str::to_owned);
        match (in_package, key.trim()) {
            (true, "name") => name = plain,
            (true, "version") => version = plain,
            _ => {}
        }
    }
    (name, version)
}

pub(super) fn manifest_version(
    text: &str,
    crate_name: &str,
    version: &str,
) -> Result<String, CratesError> {
    let (name, found) = manifest_identity(text);
    if name.as_deref() != Some(crate_name) {
        return Err(CratesError::NameMismatch {
            found: name,
            target: crate_name.to_owned(),
        });
    }
    resolve_version("crates_deploy", manifest_name(), found.as_deref(), version)
        .map_err(CratesError::Refused)
}

pub(crate) fn crates_version(
    files: &[PackageFile],
    crate_name: &str,
    version: &str,
) -> Result<String, CratesError> {
    let mapped = crates_package_paths(files).map_err(CratesError::Paths)?;
    let Some(manifest_row) = mapped.iter().find(|rel_row| {
        let (_, ref rel) = **rel_row;
        rel == manifest_name()
    }) else {
        return Err(CratesError::NoManifest);
    };
    let (ref manifest, _) = *manifest_row;
    let text = path_io::read_to_string(manifest).map_err(CratesError::Io)?;
    manifest_version(&text, crate_name, version)
}
