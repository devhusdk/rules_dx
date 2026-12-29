use super::locks_licenses::{
    CRATE_LIMITS, LicensedPackage, MANIFEST_BYTES, has_cached_license_file, is_license_file,
    read_cached_member,
};
use dx_lockfiles::gemfile_lock;
use flate2::read::GzDecoder;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::path::PathBuf;

#[derive(serde::Deserialize)]
struct HubLock {
    #[serde(default)]
    packages: Vec<HubPackage>,
}

#[derive(serde::Deserialize)]
struct HubPackage {
    name: String,
    version: String,
    #[serde(default)]
    archives: Vec<HubArchive>,
}

#[derive(serde::Deserialize)]
struct HubArchive {
    sha256: String,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    urls: Vec<String>,
}

impl HubArchive {
    fn format(&self) -> dx_archive::Format {
        if self.kind.as_deref() == Some("zip") {
            return dx_archive::Format::Zip;
        }
        self.urls
            .iter()
            .find_map(|url| dx_archive::Format::from_name(url))
            .unwrap_or(dx_archive::Format::TarGz)
    }
}

#[derive(serde::Deserialize)]
struct CpanMeta {
    #[serde(default)]
    license: CpanLicenses,
}

#[derive(Default, serde::Deserialize)]
#[serde(untagged)]
enum CpanLicenses {
    Many(Vec<String>),
    One(String),
    #[default]
    None,
}

fn bare(version: &str) -> &str {
    version.strip_prefix('v').unwrap_or(version)
}

#[inline]
pub fn fill_archive_licenses(
    licensed: &mut [LicensedPackage],
    hub_locks: &[String],
    caches: &[PathBuf],
) -> Result<BTreeSet<(String, String)>, String> {
    let mut archives: BTreeMap<(String, String), Vec<HubArchive>> = BTreeMap::new();
    for text in hub_locks {
        let lock: HubLock = serde_json::from_str(text).map_err(|error| error.to_string())?;
        for package in lock.packages {
            archives
                .entry((package.name, bare(&package.version).to_owned()))
                .or_default()
                .extend(package.archives);
        }
    }
    let mut with_text = BTreeSet::new();
    for entry in licensed {
        let key = (entry.name.clone(), bare(&entry.version).to_owned());
        let Some(found) = archives.get(&key) else {
            continue;
        };
        for archive in found {
            let checksum = ("sha256", archive.sha256.as_str());
            if has_cached_license_file(caches, checksum, archive.format()) {
                let _new = with_text.insert((entry.name.clone(), entry.version.clone()));
            }
            if entry.license == "UNKNOWN"
                && let Some(license) = cpan_archive_license(caches, checksum, archive.format())
            {
                entry.license = license;
            }
        }
    }
    Ok(with_text)
}

fn cpan_archive_license(
    caches: &[PathBuf],
    checksum: (&str, &str),
    format: dx_archive::Format,
) -> Option<String> {
    caches.iter().find_map(|cache| {
        read_cached_member(
            cache,
            checksum,
            format,
            |entry| {
                entry
                    .split_once('/')
                    .is_some_and(|(_, path)| path == "META.json")
            },
            |body| {
                let mut text = String::new();
                let _read = body.take(MANIFEST_BYTES).read_to_string(&mut text)?;
                Ok(cpan_meta_license(&text))
            },
        )
    })
}

fn cpan_meta_license(json: &str) -> Option<String> {
    let meta: CpanMeta = serde_json::from_str(json).ok()?;
    let names = match meta.license {
        CpanLicenses::Many(names) => names,
        CpanLicenses::One(name) => vec![name],
        CpanLicenses::None => return None,
    };
    let licenses: Vec<&str> = names
        .iter()
        .map(|name| cpan_license(name))
        .collect::<Option<_>>()?;
    (!licenses.is_empty()).then(|| licenses.join(" OR "))
}

fn cpan_license(name: &str) -> Option<&'static str> {
    Some(match name {
        "agpl_3" => "AGPL-3.0-only",
        "apache_1_1" => "Apache-1.1",
        "apache_2_0" => "Apache-2.0",
        "artistic_1" => "Artistic-1.0",
        "artistic_2" => "Artistic-2.0",
        "bsd" => "BSD-3-Clause",
        "freebsd" => "BSD-2-Clause",
        "gpl_1" => "GPL-1.0-only",
        "gpl_2" => "GPL-2.0-only",
        "gpl_3" => "GPL-3.0-only",
        "lgpl_2_1" => "LGPL-2.1-only",
        "lgpl_3_0" => "LGPL-3.0-only",
        "mit" => "MIT",
        "mozilla_1_0" => "MPL-1.0",
        "mozilla_1_1" => "MPL-1.1",
        "openssl" => "OpenSSL",
        "perl_5" => "Artistic-1.0-Perl OR GPL-1.0-or-later",
        "qpl_1_0" => "QPL-1.0",
        "zlib" => "Zlib",
        _ => return None,
    })
}

#[must_use]
#[inline]
pub fn gems_with_text(
    locks: &[(String, String)],
    caches: &[PathBuf],
) -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    for (_, text) in locks {
        let Ok(lock) = gemfile_lock::parse(text) else {
            continue;
        };
        for gem in lock.gems {
            let (version, _) = gemfile_lock::split_platform(gem.version);
            if gem
                .sha256
                .is_some_and(|sha256| gem_has_license_file(caches, sha256))
            {
                let _new = found.insert((gem.name.to_owned(), version.to_owned()));
            }
        }
    }
    found
}

fn gem_has_license_file(caches: &[PathBuf], sha256: &str) -> bool {
    caches.iter().any(|cache| {
        read_cached_member(
            cache,
            ("sha256", sha256),
            dx_archive::Format::Tar,
            |entry| entry == "data.tar.gz",
            |body| {
                let mut licensed = false;
                dx_archive::visit_decoded_tar(
                    GzDecoder::new(body),
                    CRATE_LIMITS,
                    |entry, kind, _| {
                        licensed |= kind == dx_archive::EntryKind::File && is_license_file(entry);
                        Ok(())
                    },
                )?;
                Ok(licensed.then(String::new))
            },
        )
        .is_some()
    })
}
