use super::error::CratesError;
use super::manifest_name;
use super::vendor::crates_package_paths;
use crate::api_compat::{ApiCheckError, fetch, fetch_to, latest_published};
use dx_atomic_fs::path_io;
use dx_ecosystems::Ecosystem;
use std::collections::HashMap;
use std::fs;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) const CRATES_INDEX: &str = "https://index.crates.io";
pub(crate) const CRATES_DL: &str = "https://static.crates.io/crates";
const CRATES_FETCH_LIMIT: u64 = 64 << 20;

pub(super) fn index_path(name: &str) -> String {
    let name_next = name.to_ascii_lowercase();
    match name_next.len() {
        1 => format!("1/{name_next}"),
        2 => format!("2/{name_next}"),
        3 => format!("3/{}/{name_next}", name_next.get(..1).unwrap_or_default()),
        _ => format!(
            "{}/{}/{name_next}",
            name_next.get(..2).unwrap_or_default(),
            name_next.get(2..4).unwrap_or_default()
        ),
    }
}

pub(super) fn published_below(
    crate_name: &str,
    next: &str,
) -> Result<Option<String>, ApiCheckError> {
    let url = format!("{CRATES_INDEX}/{}", index_path(crate_name));
    Ok(fetch(&url, CRATES_FETCH_LIMIT)?
        .and_then(|body| latest_published(&String::from_utf8_lossy(&body), next)))
}

pub(crate) fn fetch_published_crate(
    index: &str,
    dl: &str,
    name: &str,
    version: &str,
    files: &[PathBuf],
    dest_dir: &Path,
) -> Result<PathBuf, CratesError> {
    let mapped = crates_package_paths(files).map_err(CratesError::Paths)?;
    let not_published = || CratesError::NotPublished {
        name: name.to_owned(),
        version: version.to_owned(),
    };
    let index_url = format!("{index}/{}", index_path(name));
    let body = fetch(&index_url, CRATES_FETCH_LIMIT)
        .map_err(CratesError::Fetch)?
        .unwrap_or_default();
    let expected = String::from_utf8_lossy(&body)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|entry| entry.get("vers").and_then(serde_json::Value::as_str) == Some(version))
        .and_then(|entry| {
            entry
                .get("cksum")
                .and_then(serde_json::Value::as_str)
                .map(str::to_ascii_lowercase)
        })
        .ok_or_else(not_published)?;
    path_io::create_dir_all(dest_dir).map_err(CratesError::Io)?;
    let file_name = format!("{name}-{version}.crate");
    let dest = dest_dir.join(&file_name);
    let checked = fetch_to(
        &format!("{dl}/{name}/{version}/download"),
        &dest,
        CRATES_FETCH_LIMIT,
    )
    .map_err(CratesError::Fetch)
    .and_then(|found| if found { Ok(()) } else { Err(not_published()) })
    .and_then(|()| {
        let got =
            dx_digest::sha256_file_hex(&dest).map_err(|source| CratesError::InvalidCrate {
                file_name: file_name.clone(),
                source,
            })?;
        if got == expected {
            Ok(())
        } else {
            Err(CratesError::ChecksumMismatch {
                file_name: file_name.clone(),
                expected,
                got,
            })
        }
    })
    .and_then(|()| check_crate_members(&dest, &file_name, &format!("{name}-{version}/"), &mapped));
    match checked {
        Ok(()) => Ok(dest),
        Err(error) => {
            if let Err(cleanup) = fs::remove_file(&dest) {
                dx_output::write_stderr(
                    &mut io::stderr(),
                    format_args!("crates_deploy: remove {}: {cleanup}\n", dest.display()),
                );
            }
            Err(error)
        }
    }
}

fn check_crate_members(
    path: &Path,
    file_name: &str,
    prefix: &str,
    mapped: &[(PathBuf, String)],
) -> Result<(), CratesError> {
    let invalid = |source| CratesError::InvalidCrate {
        file_name: file_name.to_owned(),
        source,
    };
    let mut pinned = HashMap::new();
    for src_row in mapped {
        let (ref src, ref rel) = *src_row;
        let digest = dx_digest::sha256_file_hex(src).map_err(CratesError::Paths)?;
        let key = if rel == manifest_name() {
            format!("{}.orig", manifest_name())
        } else {
            rel.clone()
        };
        let _unused12 = pinned.insert(key, digest);
    }
    let generated = [
        manifest_name(),
        Ecosystem::Cargo.lockfile(),
        ".cargo_vcs_info.json",
    ];
    let open = File::open(path).map_err(invalid)?;
    let mut foreign: Option<(String, &'static str)> = None;
    dx_archive::visit(
        open,
        dx_archive::Format::TarGz,
        dx_archive::Limits::default(),
        |member, kind, body| {
            if foreign.is_some() {
                return Ok(());
            }
            let Some(rel) = member.strip_prefix(prefix) else {
                foreign = Some((member.to_owned(), "is outside the crate directory"));
                return Ok(());
            };
            match kind {
                dx_archive::EntryKind::Dir => return Ok(()),
                dx_archive::EntryKind::File => {}
                dx_archive::EntryKind::Symlink
                | dx_archive::EntryKind::HardLink
                | dx_archive::EntryKind::Other => {
                    foreign = Some((member.to_owned(), "is not a regular file"));
                    return Ok(());
                }
            }
            if generated.contains(&rel) {
                return Ok(());
            }
            match pinned.get(rel) {
                None => foreign = Some((member.to_owned(), "is not a pinned source file")),
                Some(want) if *want != dx_digest::sha256_reader_hex(body)? => {
                    foreign = Some((member.to_owned(), "differs from the pinned source file"));
                }
                Some(_) => {}
            }
            Ok(())
        },
    )
    .map_err(invalid)?;
    match foreign {
        Some((member, reason)) => Err(CratesError::ForeignMember {
            file_name: file_name.to_owned(),
            member,
            reason,
        }),
        None => Ok(()),
    }
}
