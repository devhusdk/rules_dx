use super::error::NpmError;
use super::manifest_name;
use super::policy::{npm_access_error, npm_provenance_error};
use crate::Env;
use crate::archive::{LISTING_LIMITS, archive_read_member, basename, tar_archive};
use crate::config::stderr_line;
use crate::stage::{PackageFile, package_relative_paths, resolve_runfile};
use alloc::collections::BTreeMap;
use dx_os_sys_core::fs::is_executable;
use std::fs;
use std::fs::File;
use std::io;
use std::path::Path;
use std::path::PathBuf;

#[derive(Debug, serde::Deserialize)]
pub(super) struct NpmFeed {
    access: String,
    pub(super) files: Vec<String>,
    pub(super) name: String,
    provenance: String,
    registry: String,
    sha256: String,
    tag: String,
}

pub(crate) fn npm_package_paths(srcs: &[PathBuf]) -> io::Result<Vec<(PathBuf, String)>> {
    let files: Vec<PackageFile> = srcs.iter().cloned().map(PackageFile::from).collect();
    package_relative_paths(&files, manifest_name(), "npm pack")
}

pub(crate) fn npm_tar_members(tgz_path: &Path) -> io::Result<Vec<String>> {
    let file = File::open(tgz_path)?;
    let mut members = Vec::new();
    dx_archive::visit(
        file,
        dx_archive::Format::TarGz,
        LISTING_LIMITS,
        |name, _, _| {
            members.push(name.to_owned());
            Ok(())
        },
    )?;
    Ok(members)
}

pub(super) fn npm_manifest_version(manifest: &serde_json::Value) -> String {
    manifest
        .get("version")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned()
}

pub(super) fn npm_pack_version(tgz_path: &Path) -> Result<String, NpmError> {
    let body = archive_read_member(tgz_path, &format!("package/{}", manifest_name()))
        .map_err(NpmError::ManifestRead)?;
    let manifest = serde_json::from_slice(&body).map_err(NpmError::ManifestJson)?;
    Ok(npm_manifest_version(&manifest))
}

pub(super) fn parse_npm_feed(body: &str) -> io::Result<NpmFeed> {
    serde_json::from_str(body).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("feed JSON is invalid: {error}"),
        )
    })
}

pub(crate) fn npm_verify_pack(
    tgz_path: &Path,
    feed_path: &Path,
) -> io::Result<(String, String, String, String, String)> {
    let body = fs::read_to_string(feed_path)?;
    let NpmFeed {
        name,
        tag,
        registry,
        access,
        provenance,
        sha256: expected,
        files,
    } = parse_npm_feed(&body)?;
    let actual = dx_digest::sha256_file_hex(tgz_path)?;
    if !dx_digest::verify(&expected, &actual) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "checksum mismatch for {} (expected {expected}, actual {actual})",
                tgz_path.display(),
            ),
        ));
    }
    let members = npm_tar_members(tgz_path)?;
    if members != files {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "pack members mismatch for {}: {members:?}",
                tgz_path.display()
            ),
        ));
    }
    if let Some(error) = npm_access_error(&name, &access)
        .or_else(|| npm_provenance_error(&access, &registry, &provenance))
    {
        return Err(io::Error::new(io::ErrorKind::InvalidData, error));
    }
    Ok((name, tag, registry, access, provenance))
}

pub(crate) fn npm_check_staged(staged_tgz: &Path, feed_path: &Path) -> io::Result<()> {
    let expected = parse_npm_feed(&fs::read_to_string(feed_path)?)?.sha256;
    let actual = dx_digest::sha256_file_hex(staged_tgz)?;
    if !dx_digest::verify(&expected, &actual) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "checksum mismatch for {} (expected {expected}, actual {actual})",
                staged_tgz.display(),
            ),
        ));
    }
    Ok(())
}

pub(crate) fn npm_find_pack_inputs(
    env: &Env,
    feed_rloc: &str,
    tarball_rloc: &str,
) -> io::Result<(PathBuf, PathBuf)> {
    let feed_path = resolve_runfile(env, feed_rloc)?;
    let tgz_path = resolve_runfile(env, tarball_rloc)?;
    Ok((feed_path, tgz_path))
}

#[inline]
#[must_use]
pub fn npm_pack_main(argv: &[String]) -> i32 {
    let [
        _,
        ref package,
        ref tag,
        ref registry,
        ref access,
        ref provenance,
        ref tgz_out,
        ref feed_out,
        ref srcs @ ..,
    ] = *argv
    else {
        stderr_line(format_args!(
            "usage: npm_pack <package> <tag> <registry> <access> <provenance> <tgz_out> <feed_out> <src...>"
        ));
        return 1;
    };
    if srcs.is_empty() {
        stderr_line(format_args!(
            "usage: npm_pack <package> <tag> <registry> <access> <provenance> <tgz_out> <feed_out> <src...>"
        ));
        return 1;
    }
    let package_owned = package.clone();
    let tag_next = tag.clone();
    let registry_owned = registry.clone();
    let access_owned = access.clone();
    let provenance_owned = provenance.clone();
    let tgz_out_path = PathBuf::from(tgz_out);
    let feed_out_path = PathBuf::from(feed_out);
    let srcs_path: Vec<PathBuf> = srcs.iter().map(PathBuf::from).collect();
    match npm_create_pack(&NpmPack {
        access: &access_owned,
        feed_out: &feed_out_path,
        package: &package_owned,
        provenance: &provenance_owned,
        registry: &registry_owned,
        srcs: &srcs_path,
        tag: &tag_next,
        tgz_out: &tgz_out_path,
    }) {
        Ok(_) => 0,
        Err(error) => {
            stderr_line(format_args!("npm_pack: {error}"));
            1i32
        }
    }
}

pub(crate) struct NpmPack<'input> {
    pub(super) access: &'input str,
    pub(super) feed_out: &'input Path,
    pub(super) package: &'input str,
    pub(super) provenance: &'input str,
    pub(super) registry: &'input str,
    pub(super) srcs: &'input [PathBuf],
    pub(super) tag: &'input str,
    pub(super) tgz_out: &'input Path,
}

pub(crate) fn npm_create_pack(pack: &NpmPack<'_>) -> io::Result<String> {
    let NpmPack {
        access,
        feed_out,
        package,
        provenance,
        registry,
        srcs,
        tag,
        tgz_out,
    } = *pack;
    if let Some(error) = npm_access_error(package, access)
        .or_else(|| npm_provenance_error(access, registry, provenance))
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, error));
    }
    let mut members: BTreeMap<String, (Vec<u8>, u32)> = BTreeMap::new();
    for (src, rel) in npm_package_paths(srcs)? {
        let data = fs::read(&src)?;
        let member = format!("package/{rel}");
        let mode = if is_executable(&fs::metadata(&src)?) {
            0o755
        } else {
            0o644
        };
        drop(members.insert(member, (data, mode)));
    }
    let tar = tar_archive(members.iter().map(|(member, entry)| {
        let (ref data, ref mode) = *entry;
        (member.as_str(), data.as_slice(), *mode)
    }))?;
    let gz = dx_archive::gzip(&tar)?;
    if let Some(parent) = tgz_out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(tgz_out, &gz)?;
    let digest = dx_digest::sha256_file_hex(tgz_out)?;
    let names: Vec<String> = members.keys().cloned().collect();
    let tgz_base = basename(tgz_out)?;
    let feed = dx_atomic_fs::json::render_json(&serde_json::json!({
        "access": access,
        "files": names,
        "name": package,
        "provenance": provenance,
        "registry": registry,
        "sha256": digest,
        "tag": tag,
        "tarball": tgz_base,
    }))?;
    if let Some(parent) = feed_out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(feed_out, feed.as_bytes())?;
    Ok(digest)
}
