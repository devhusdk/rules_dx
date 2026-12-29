use super::manifest_name;
use crate::stage::{PackageFile, package_relative_paths};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(super) fn crates_package_paths(
    crate_files: &[PackageFile],
) -> io::Result<Vec<(PathBuf, String)>> {
    if crate_files.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "crates vendor: need at least one crate source file",
        ));
    }
    package_relative_paths(crate_files, manifest_name(), "crates vendor")
}

pub(super) fn crates_build_vendor(
    crate_files: &[PackageFile],
    outdir: &Path,
    crate_name: &str,
    version: &str,
) -> io::Result<PathBuf> {
    let mapped = crates_package_paths(crate_files)?;
    let house = outdir.join(format!("{crate_name}-vendor"));
    let vendor_dir = house.join("vendor").join(crate_name);
    let registry_dir = house.join("registry").join(crate_name).join(version);
    fs::create_dir_all(&vendor_dir)?;
    fs::create_dir_all(&registry_dir)?;
    let mut entries: Vec<(String, String)> = Vec::new();
    for src_row in &mapped {
        let (ref src, ref base) = *src_row;
        let want = dx_digest::sha256_file_hex(src)?;
        for dest_dir in [&vendor_dir, &registry_dir] {
            let dest = dest_dir.join(base);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            dx_atomic_fs::copy_scratch(src, &dest)?;
            let got = dx_digest::sha256_file_hex(&dest)?;
            if want != got {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "crates vendor: byte mismatch for {base} (expected sha256 {want}, got {got})"
                    ),
                ));
            }
        }
        entries.push((base.clone(), want));
    }
    entries.sort();
    let package_digest = dx_digest::sha256_hex(
        entries
            .iter()
            .map(|base_row| {
                let (ref base, ref digest) = *base_row;
                format!("{base}:{digest}")
            })
            .collect::<Vec<_>>()
            .join("\n")
            .as_bytes(),
    );
    let mut files = serde_json::Map::new();
    for base_row in &entries {
        let (ref base, ref digest) = *base_row;
        let _unused16 = files.insert(base.clone(), serde_json::Value::String(digest.clone()));
    }
    let checksum_body = dx_atomic_fs::json::render_json(&serde_json::json!({
        "files": serde_json::Value::Object(files),
        "package": package_digest,
    }))?;
    fs::write(
        vendor_dir.join(".cargo-checksum.json"),
        checksum_body.as_bytes(),
    )?;
    let index_body = dx_atomic_fs::json::render_json(&serde_json::json!({
        "files": entries
            .iter()
            .map(|base_row| { let (ref base, ref digest) = *base_row; serde_json::json!({"name": base, "sha256": digest}) })
            .collect::<Vec<_>>(),
        "name": crate_name,
        "version": version,
    }))?;
    fs::write(registry_dir.join("index.json"), index_body.as_bytes())?;
    Ok(house)
}
