extern crate alloc;

pub mod candidate;
pub mod cell;
mod deploy;
pub mod ledger;
pub mod modules;
mod provenance;
mod publish;
mod spdx;
mod tool;

use alloc::collections::BTreeSet;
use core::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use base64::{Engine as _, engine::general_purpose::STANDARD};

pub use publish::{
    PublishDryRunInputs, PublishDryRunOutcome, PublishError, REPORT_SCHEMA, publish_dry_run_check,
};

pub use deploy::{
    BcrDeployConfig, DeployError, ReleaseDeployConfig, SigningDeployConfig, bcr_deploy,
    release_deploy_tool_main, signing_deploy,
};
pub use ledger::{LedgerError, OpRecord, OpState, ledger_exit, render_ledger};
pub use provenance::ProvenanceError;
pub use spdx::SpdxError;
pub use tool::release_tool_run;

pub use dx_release_notice::{
    NoticeError, NoticeTextError, bin_cannot_write, bin_error, bin_usage, inventory,
    notice_entry_body, notice_entry_header, notice_header_count, notice_text_matches,
    notice_verify_files, render_notice, runtimes, verify_notice_text, write_notice,
};

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_deploy_tools::Env;
use dx_deploy_tools::signing::{CosignError, check_pin, sign_one};
pub use dx_deploy_tools::signing::{
    CosignPin, cosign_git_version, sign_argv as signing_sign_argv, signing_version_ok,
    verify_argv as signing_verify_argv,
};
use dx_error::DxError;
use dx_fingerprint::FingerprintError;
use spdx::{SpdxChecksum, SpdxDocument};

use candidate::{CandidateError, GitError};
use cell::CellError;

pub use dx_audit::notice_manifest::{
    NoticeEntry, notice_text_path_error, notice_text_sha256, parse_notice_manifest,
    render_notice_manifest,
};

macro_rules! release_repository {
    () => {
        "https://github.com/devhusdk/rules_dx"
    };
}

pub const RELEASE_REPOSITORY: &str = release_repository!();
pub const RELEASE_REMOTE: &str = concat!(release_repository!(), ".git");

pub const BCR_WANT_MODULE: &str = "rules_dx";
pub const SIGNING_TRUST_ROOT: &str = "https://tuf-repo-cdn.sigstore.dev";
pub const SIGNING_BUNDLE_MEDIA_TYPE: &str = "application/vnd.dev.sigstore.bundle.v0.3+json";
pub const SIGNING_ISSUER_DEFAULT: &str = "https://token.actions.githubusercontent.com";
pub const PROVENANCE_BUILDER_RELEASE: &str =
    concat!(release_repository!(), "/.github/workflows/release.yml");

const BCR_PR_PREFIX: &str = "https://github.com/bazelbuild/bazel-central-registry/pull/";

#[derive(Debug, thiserror::Error)]
pub enum BcrError {
    #[error("cannot hash {}: {source}", .path.display())]
    Hash { path: PathBuf, source: io::Error },
    #[error(
        "bcr: candidate source.json integrity mismatch: archive sha256 {digest} wants {want:?}, metadata carries {have:?} (refusing to replace immutable version artifacts)"
    )]
    IntegrityMismatch {
        digest: String,
        want: String,
        have: String,
    },
    #[error("bcr: invalid sha256 digest {digest:?}: want 64 lowercase hex chars")]
    InvalidDigest {
        digest: String,
        source: dx_digest::DigestError,
    },
    #[error("bcr: invalid module '{module}': want 'rules_dx'")]
    InvalidModule { module: String },
    #[error(
        "bcr: invalid version '{version}': want SemVer MAJOR.MINOR.PATCH (for example '1.2.3-rc1')"
    )]
    InvalidVersion { version: String },
    #[error("{0}")]
    Io(#[source] PathIoError),
    #[error("cannot render JSON: {0}")]
    Render(#[source] FingerprintError),
    #[error("bcr: candidate source.json is not JSON (interrupted publication?): {0}")]
    SourceNotJson(#[source] serde_json::Error),
    #[error("bcr: candidate source.json strip_prefix mismatch: want {want:?}, got {have:?}")]
    StripPrefixMismatch { want: String, have: String },
    #[error(
        "bcr: this target only checks the shape (BCR_DRY_RUN=1); the bcr job in .github/workflows/release-consumer.yml submits"
    )]
    SubmittedByWorkflow,
    #[error(
        "bcr: version 0.0.0 is unpublishable (shape check only); candidate source metadata needs an owner-approved SemVer release version"
    )]
    UnpublishableVersion,
    #[error("bcr: candidate source.json url mismatch: want {want:?}, got {have:?}")]
    UrlMismatch { want: String, have: String },
}

#[derive(Debug, thiserror::Error)]
pub enum TagError {
    #[error("release: {0}")]
    Candidate(#[source] CandidateError),
    #[error(
        "release: live release of {tag} needs the candidate commit: release_driver {tag} <commit>"
    )]
    NoCommit { tag: String },
    #[error("release: real release needs RELEASE_APPROVE=1 plus explicit owner approval")]
    NotApproved,
    #[error("release: tag {tag} must be v<SemVer>")]
    NotVPrefixed { tag: String },
    #[error(
        "release: placeholder tag v0.0.0-dryrun is dry-run only; pass a real SemVer tag already pushed to the remote"
    )]
    PlaceholderTag,
    #[error(
        "release: remote tag {tag} points at {sha}, candidate is {commit} (git ls-remote --tags {remote})"
    )]
    RemoteMismatch {
        tag: String,
        sha: String,
        commit: String,
        remote: String,
    },
    #[error(
        "{source} (git ls-remote --tags {remote}); push it beforehand with owner approval (this program never creates or pushes tags)"
    )]
    RemoteTag {
        remote: String,
        source: CandidateError,
    },
    #[error(
        "release: cannot verify remote tag {tag} (git ls-remote --tags {remote} failed: {source}); push it beforehand with owner approval (this program never creates or pushes tags)"
    )]
    RemoteUnreadable {
        tag: String,
        remote: String,
        source: GitError,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum ReleaseError {
    #[error("{0}")]
    Candidate(#[from] CandidateError),
    #[error("release_cell: {0}")]
    Cell(#[from] CellError),
    #[error("{tool}: {source}")]
    Io {
        tool: &'static str,
        source: PathIoError,
    },
    #[error("{0}")]
    Ledger(#[from] LedgerError),
    #[error("publish_dry_run_check: missing required {name} <path>")]
    MissingFlag { name: &'static str },
    #[error("{tool}: BUILD_WORKSPACE_DIRECTORY must be an absolute path (run with bazel run)")]
    NoWorkspace { tool: &'static str },
    #[error("{0}")]
    Publish(#[from] PublishError),
    #[error("{0}")]
    Tag(#[from] TagError),
}

#[derive(Debug, thiserror::Error)]
pub enum SbomError {
    #[error("path {} has no UTF-8 basename", .path.display())]
    Basename { path: PathBuf },
    #[error("provenance: invalid builder '{builder}': want '{PROVENANCE_BUILDER_RELEASE}'")]
    Builder { builder: String },
    #[error("cannot hash {}: {source}", .path.display())]
    Hash { path: PathBuf, source: io::Error },
    #[error("cannot read the integrity '{integrity}' of {package} {version} in the pnpm lock")]
    Integrity {
        integrity: String,
        package: String,
        version: String,
    },
    #[error("{0}")]
    Io(#[from] PathIoError),
    #[error("SBOM file list {listing} must give a name line and a path line for each file")]
    Listing { listing: String },
    #[error("{0}")]
    Lock(#[source] DxError),
    #[error("unknown lock kind '{kind}': want npm, go, maven or pip")]
    LockKind { kind: String },
    #[error("{0}")]
    Manifest(#[source] DxError),
    #[error("{0}")]
    Provenance(#[source] ProvenanceError),
    #[error("provenance is not an in-toto statement: {0}")]
    ProvenanceJson(#[source] serde_json::Error),
    #[error("cannot render JSON: {0}")]
    Render(#[source] FingerprintError),
    #[error("{0}")]
    Runtimes(#[source] runtimes::RuntimesError),
    #[error("{0}")]
    Spdx(#[source] SpdxError),
    #[error("sbom SPDX is not a document: {0}")]
    SpdxJson(#[source] serde_json::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum SigningError {
    #[error("{0}")]
    Cosign(#[source] CosignError),
    #[error("signing: need at least one artifact")]
    NoAssets,
    #[error("signing: missing SIGNING_IDENTITY (owner-approved release workflow identity)")]
    NoIdentity,
    #[error("signing: {0}")]
    Outdir(#[source] PathIoError),
    #[error("{0}")]
    Pin(#[source] CosignError),
    #[error("{0}")]
    Sign(String),
}

#[derive(Debug)]
pub struct GitState {
    pub head: String,
    pub tag_commit: Option<String>,
    pub tree_dirty: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SbomEntry {
    checksums: Vec<SpdxChecksum>,
    license: String,
    package: String,
    set: String,
    source: Option<(&'static str, String)>,
    version: String,
}

impl From<NoticeEntry> for SbomEntry {
    #[inline]
    fn from(entry: NoticeEntry) -> Self {
        Self {
            checksums: Vec::new(),
            license: entry.license,
            package: entry.package,
            set: entry.set,
            source: None,
            version: entry.version,
        }
    }
}

fn basename(path: &Path) -> Result<String, SbomError> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| SbomError::Basename {
            path: path.to_path_buf(),
        })
}

fn sha256_of(path: &Path) -> Result<String, SbomError> {
    dx_digest::sha256_file_hex(path).map_err(|source| SbomError::Hash {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn pretty_json<T>(value: &T) -> Result<String, FingerprintError>
where
    T: serde::Serialize + ?Sized,
{
    let value = serde_json::to_value(value).map_err(FingerprintError::from)?;
    dx_fingerprint::to_json_ascii_pretty(&value)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SbomFile {
    pub digest: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SbomSubject {
    Artifact(SbomFile),
    Deploy(Vec<SbomFile>),
}

const DEPLOY_COMMENT: &str = "Lists the Rust crates the files depend on and the packages of the lock files the SBOM was given. It does not list other dependencies.";

struct Described {
    base: String,
    checksums: Vec<SpdxChecksum>,
    comment: String,
    digest: String,
    files: Vec<spdx::SpdxFile>,
    purl_version: String,
}

fn sha256_checksum(digest: &str) -> SpdxChecksum {
    SpdxChecksum {
        algorithm: spdx::SHA256.to_owned(),
        value: digest.to_owned(),
    }
}

fn describe(subject: &SbomSubject, package: &str) -> Described {
    let (files, comment) = match subject {
        SbomSubject::Artifact(file) => (core::slice::from_ref(file), String::new()),
        SbomSubject::Deploy(files) => (files.as_slice(), DEPLOY_COMMENT.to_owned()),
    };
    if let [file] = files {
        return Described {
            base: file.name.clone(),
            checksums: vec![sha256_checksum(&file.digest)],
            comment,
            digest: file.digest.clone(),
            files: vec![spdx::SpdxFile {
                id: "SPDXRef-File".to_owned(),
                name: file.name.clone(),
                checksums: vec![sha256_checksum(&file.digest)],
            }],
            purl_version: format!("@{}", file.digest),
        };
    }
    let listing: String = files
        .iter()
        .flat_map(|file| [file.digest.as_str(), "  ", file.name.as_str(), "\n"])
        .collect();
    Described {
        base: package.to_owned(),
        checksums: Vec::new(),
        comment,
        digest: dx_digest::sha256_hex(listing.as_bytes()),
        files: files
            .iter()
            .zip(1u32..)
            .map(|(file, index)| spdx::SpdxFile {
                id: format!("SPDXRef-File-{index}"),
                name: file.name.clone(),
                checksums: vec![sha256_checksum(&file.digest)],
            })
            .collect(),
        purl_version: String::new(),
    }
}

#[inline]
pub fn render_spdx(
    base: &str,
    digest: &str,
    package: &str,
    supplier: &str,
) -> Result<String, SbomError> {
    render_spdx_with_crates(base, digest, package, supplier, &[])
}

#[inline]
pub fn render_spdx_with_crates(
    base: &str,
    digest: &str,
    package: &str,
    supplier: &str,
    crates: &[SbomEntry],
) -> Result<String, SbomError> {
    let subject = SbomSubject::Artifact(SbomFile {
        digest: digest.to_owned(),
        name: base.to_owned(),
    });
    render_spdx_full(&subject, package, supplier, crates, &[])
}

#[inline]
pub fn render_spdx_full(
    subject: &SbomSubject,
    package: &str,
    supplier: &str,
    crates: &[SbomEntry],
    runtimes: &[runtimes::RuntimeRecord],
) -> Result<String, SbomError> {
    let described = describe(subject, package);
    let mut document = spdx::Document::new(
        &format!("{package}-{}", described.base),
        &format!(
            "{RELEASE_REPOSITORY}/releases/{}-{}",
            described.base, described.digest
        ),
        &["Tool: rules_dx-sbom-1.0"],
    );
    document.files = described.files;
    document.packages = vec![spdx::SpdxPackage {
        id: "SPDXRef-Package".to_owned(),
        name: package.to_owned(),
        comment: described.comment,
        supplier: if supplier == spdx::NOASSERTION {
            supplier.to_owned()
        } else {
            format!("Organization: {supplier}")
        },
        download_location: spdx::NOASSERTION.to_owned(),
        files_analyzed: Some(false),
        checksums: described.checksums,
        external_refs: vec![spdx::SpdxExternalRef {
            category: "PACKAGE-MANAGER".to_owned(),
            ref_type: "purl".to_owned(),
            locator: format!("pkg:generic/{package}{}", described.purl_version),
        }],
        ..spdx::SpdxPackage::default()
    }];
    document.relationships = vec![spdx::describes("SPDXRef-Package")];
    if let SbomSubject::Deploy(_) = subject {
        for file in &document.files {
            document
                .relationships
                .push(spdx::contains("SPDXRef-Package", &file.id));
        }
    }
    let mut sorted: Vec<&SbomEntry> = crates.iter().collect();
    sorted.sort_by(|item, right| {
        (&item.package, &item.version).cmp(&(&right.package, &right.version))
    });
    let mut ids = BTreeSet::new();
    for entry in sorted {
        let mut id = crate_spdx_id(&entry.package, &entry.version);
        while !ids.insert(id.clone()) {
            id.push('-');
        }
        let ecosystem = match entry.set.as_str() {
            "npm" => "npm",
            "go" => "golang",
            "maven" => "maven",
            "pip" => "pypi",
            _ => "cargo",
        };
        document
            .relationships
            .push(spdx::contains("SPDXRef-Package", &id));
        document.packages.push(spdx::SpdxPackage {
            id,
            name: entry.package.clone(),
            version: entry.version.clone(),
            checksums: entry.checksums.clone(),
            license_declared: entry.license.clone(),
            download_location: spdx::NOASSERTION.to_owned(),
            external_refs: vec![spdx::SpdxExternalRef {
                category: "PACKAGE-MANAGER".to_owned(),
                ref_type: "purl".to_owned(),
                locator: dx_sbom::purl(
                    ecosystem,
                    &entry.package,
                    &entry.version,
                    entry
                        .source
                        .as_ref()
                        .map(|(key, value)| (*key, value.as_str())),
                ),
            }],
            ..spdx::SpdxPackage::default()
        });
    }
    add_runtimes(&mut document, runtimes);
    pretty_json(&document).map_err(SbomError::Render)
}

fn add_runtimes(document: &mut spdx::Document, runtimes: &[runtimes::RuntimeRecord]) {
    let mut sorted: Vec<&runtimes::RuntimeRecord> = runtimes.iter().collect();
    sorted.sort_by(|item, right| (&item.name, &item.version).cmp(&(&right.name, &right.version)));
    for record in sorted {
        let id = spdx_id("Runtime", &record.name, &record.version);
        document
            .relationships
            .push(spdx::contains("SPDXRef-Package", &id));
        let os_supplied = record.redistribution == "os_supplied";
        document.packages.push(spdx::SpdxPackage {
            id: id.clone(),
            name: record.name.clone(),
            version: record.version.clone(),
            supplier: format!("Organization: {}", record.source),
            comment: if os_supplied {
                "Supplied by the operating system; no files are shipped.".to_owned()
            } else {
                String::new()
            },
            download_location: spdx::NOASSERTION.to_owned(),
            files_analyzed: Some(false),
            ..spdx::SpdxPackage::default()
        });
        for file in &record.files {
            let file_id = spdx_id(
                "RuntimeFile",
                &format!("{}-{}", record.name, record.version),
                &file.name,
            );
            document.relationships.push(spdx::contains(&id, &file_id));
            document.files.push(spdx::SpdxFile {
                id: file_id,
                name: file.name.clone(),
                checksums: vec![SpdxChecksum {
                    algorithm: spdx::SHA256.to_owned(),
                    value: file.sha256.clone(),
                }],
            });
        }
    }
}

#[inline]
pub fn render_provenance(base: &str, digest: &str, builder: &str) -> Result<String, SbomError> {
    pretty_json(&serde_json::json!({
        "_type": "https://in-toto.io/Statement/v1",
        "predicate": {
            "buildDefinition": {
                "buildType": format!("{RELEASE_REPOSITORY}/release@v1"),
                "externalParameters": {"artifact": base},
            },
            "runDetails": {
                "builder": {"id": builder},
                "metadata": {"invocationId": "dry-run"},
            },
        },
        "predicateType": "https://slsa.dev/provenance/v1",
        "subject": [{"digest": {"sha256": digest}, "name": base}],
    }))
    .map_err(SbomError::Render)
}

#[inline]
pub fn render_bcr_source(module: &str, version: &str) -> Result<String, BcrError> {
    pretty_json(&serde_json::json!({
        "docs_url": bcr_docs_url(module, version),
        "integrity": "<integrity-filled-at-release>",
        "strip_prefix": bcr_strip_prefix(module, version),
        "url": bcr_source_url(module, version),
    }))
    .map_err(BcrError::Render)
}

fn crate_spdx_id(name: &str, version: &str) -> String {
    spdx_id("Crate", name, version)
}

fn spdx_id(kind: &str, name: &str, version: &str) -> String {
    let clean: String = format!("{name}-{version}")
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    format!("SPDXRef-{kind}-{clean}")
}

#[inline]
pub fn lock_entries(kind: &str, text: &str) -> Result<Vec<SbomEntry>, SbomError> {
    use dx_audit::locks;
    use dx_audit::vuln::PackageSource;
    let (set, packages) = match kind {
        "npm" => return pnpm_entries(text),
        "go" => {
            let mut packages = locks::go_locked_packages(text, &[]).map_err(SbomError::Lock)?;
            packages.retain(|package| package.source == PackageSource::Registry);
            ("go", packages)
        }
        "maven" => {
            let mut packages = locks::parse_maven_install(text).map_err(SbomError::Lock)?;
            packages.dedup_by(|later, earlier| {
                (&later.name, &later.version) == (&earlier.name, &earlier.version)
            });
            ("maven", packages)
        }
        "pip" => ("pip", locks::parse_uv_lock(text).map_err(SbomError::Lock)?),
        other => {
            return Err(SbomError::LockKind {
                kind: other.to_owned(),
            });
        }
    };
    Ok(packages
        .into_iter()
        .filter(|package| !package.name.is_empty() && !package.version.is_empty())
        .map(|package| SbomEntry {
            checksums: Vec::new(),
            license: spdx::NOASSERTION.to_owned(),
            package: package.name,
            set: set.to_owned(),
            source: None,
            version: package.version,
        })
        .collect())
}

fn pnpm_entries(text: &str) -> Result<Vec<SbomEntry>, SbomError> {
    dx_audit::locks::pnpm_packages(text)
        .map_err(SbomError::Lock)?
        .into_iter()
        .map(|package| {
            let checksums = match package.resolution.get("integrity") {
                Some(integrity) => {
                    sri_checksums(integrity).ok_or_else(|| SbomError::Integrity {
                        integrity: integrity.clone(),
                        package: package.name.clone(),
                        version: package.reference.clone(),
                    })?
                }
                None => Vec::new(),
            };
            let source = dx_audit::locks::pnpm_purl_source(&package);
            Ok(SbomEntry {
                checksums,
                license: spdx::NOASSERTION.to_owned(),
                package: package.name,
                set: "npm".to_owned(),
                source,
                version: package.version.unwrap_or_default(),
            })
        })
        .collect()
}

fn sri_checksums(integrity: &str) -> Option<Vec<SpdxChecksum>> {
    integrity
        .split_whitespace()
        .map(|token| {
            let (name, encoded) = token.split_once('-')?;
            let (algorithm, size) = match name {
                "sha1" => ("SHA1", 20),
                "sha256" => (spdx::SHA256, 32),
                "sha384" => ("SHA384", 48),
                "sha512" => ("SHA512", 64),
                _ => return None,
            };
            let digest = STANDARD.decode(encoded).ok()?;
            (digest.len() == size).then(|| SpdxChecksum {
                algorithm: algorithm.to_owned(),
                value: dx_digest::to_hex(&digest),
            })
        })
        .collect()
}

fn read_subject(src: &Path) -> Result<SbomSubject, SbomError> {
    let Some(listing) = src.to_str().and_then(|text| text.strip_prefix('@')) else {
        return Ok(SbomSubject::Artifact(SbomFile {
            digest: sha256_of(src)?,
            name: basename(src)?,
        }));
    };
    let text = path_io::read_to_string(Path::new(listing))?;
    let lines: Vec<&str> = text.lines().collect();
    let (pairs, rest) = lines.as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() {
        return Err(SbomError::Listing {
            listing: listing.to_owned(),
        });
    }
    pairs
        .iter()
        .map(|&[name, path]| {
            Ok(SbomFile {
                digest: sha256_of(Path::new(path))?,
                name: if pairs.len() == 1 {
                    basename(Path::new(name))?
                } else {
                    name.to_owned()
                },
            })
        })
        .collect::<Result<_, _>>()
        .map(SbomSubject::Deploy)
}

#[inline]
pub fn write_spdx_locked(
    src: &Path,
    dst: &Path,
    package: &str,
    supplier: &str,
    inventory: Option<&Path>,
    runtimes: Option<&Path>,
    locks: &[(String, PathBuf)],
) -> Result<(), SbomError> {
    let subject = read_subject(src)?;
    let mut crates: Vec<SbomEntry> = match inventory {
        Some(path) => parse_notice_manifest(&path_io::read_to_string(path)?)
            .map_err(SbomError::Manifest)?
            .into_iter()
            .map(SbomEntry::from)
            .collect(),
        None => Vec::new(),
    };
    for (kind, path) in locks {
        let text = path_io::read_to_string(path)?;
        crates.extend(lock_entries(kind, &text)?);
    }
    let records = match runtimes {
        Some(path) => runtimes::read_records(path).map_err(SbomError::Runtimes)?,
        None => Vec::new(),
    };
    let text = render_spdx_full(&subject, package, supplier, &crates, &records)?;
    path_io::write_scratch(dst, text.as_bytes())?;
    Ok(())
}

#[inline]
pub fn write_provenance(src: &Path, dst: &Path, builder: &str) -> Result<(), SbomError> {
    provenance_builder_error(builder)?;
    let digest = sha256_of(src)?;
    let base = basename(src)?;
    let text = render_provenance(&base, &digest, builder)?;
    path_io::write_scratch(dst, text.as_bytes())?;
    Ok(())
}

#[inline]
pub fn write_bcr_source(dst: &Path, module: &str, version: &str) -> Result<(), BcrError> {
    let text = render_bcr_source(module, version)?;
    path_io::write_scratch(dst, text.as_bytes()).map_err(BcrError::Io)
}

#[inline]
pub fn bcr_integrity_of_digest(digest: &str) -> Result<String, BcrError> {
    let raw = dx_digest::parse_hex(digest).map_err(|source| BcrError::InvalidDigest {
        digest: digest.to_owned(),
        source,
    })?;
    Ok(format!("sha256-{}", STANDARD.encode(raw)))
}

fn bcr_candidate_version_error(version: &str) -> Result<(), BcrError> {
    if version == "0.0.0" {
        return Err(BcrError::UnpublishableVersion);
    }
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|part| part.chars().next().is_none_or(|ch| !ch.is_ascii_digit()))
    {
        return Err(BcrError::InvalidVersion {
            version: version.to_owned(),
        });
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn bcr_source_url(module: &str, version: &str) -> String {
    format!("{RELEASE_REPOSITORY}/releases/download/v{version}/{module}-{version}.tar.gz")
}

#[must_use]
#[inline]
pub fn bcr_docs_url(module: &str, version: &str) -> String {
    format!("{RELEASE_REPOSITORY}/releases/download/v{version}/{module}-{version}.docs.tar.gz")
}

#[must_use]
#[inline]
pub fn bcr_strip_prefix(module: &str, version: &str) -> String {
    format!("{module}-{version}")
}

#[inline]
pub fn render_bcr_source_for_digest(
    module: &str,
    version: &str,
    digest: &str,
) -> Result<String, BcrError> {
    if module != BCR_WANT_MODULE {
        return Err(BcrError::InvalidModule {
            module: module.to_owned(),
        });
    }
    bcr_candidate_version_error(version)?;
    let integrity = bcr_integrity_of_digest(digest)?;
    pretty_json(&serde_json::json!({
        "docs_url": bcr_docs_url(module, version),
        "integrity": integrity,
        "strip_prefix": bcr_strip_prefix(module, version),
        "url": bcr_source_url(module, version),
    }))
    .map_err(BcrError::Render)
}

#[inline]
pub fn write_bcr_source_for_archive(
    dst: &Path,
    version: &str,
    archive: &Path,
) -> Result<String, BcrError> {
    let digest = dx_digest::sha256_file_hex(archive).map_err(|source| BcrError::Hash {
        path: archive.to_path_buf(),
        source,
    })?;
    let text = render_bcr_source_for_digest(BCR_WANT_MODULE, version, &digest)?;
    path_io::write_scratch(dst, text.as_bytes()).map_err(BcrError::Io)?;
    bcr_integrity_of_digest(&digest)
}

#[inline]
pub fn bcr_candidate_error(
    source_text: &str,
    module: &str,
    version: &str,
    digest: &str,
) -> Result<(), BcrError> {
    let want_prefix = bcr_strip_prefix(module, version);
    bcr_source_error(
        source_text,
        &want_prefix,
        &bcr_source_url(module, version),
        digest,
    )
}

fn bcr_source_error(
    source_text: &str,
    want_prefix: &str,
    want_url: &str,
    digest: &str,
) -> Result<(), BcrError> {
    let value: serde_json::Value =
        serde_json::from_str(source_text).map_err(BcrError::SourceNotJson)?;
    let want_integrity = bcr_integrity_of_digest(digest)?;
    let integrity = value
        .get("integrity")
        .and_then(|field| field.as_str())
        .unwrap_or("");
    if integrity != want_integrity {
        return Err(BcrError::IntegrityMismatch {
            digest: digest.to_owned(),
            want: want_integrity,
            have: integrity.to_owned(),
        });
    }
    let prefix = value
        .get("strip_prefix")
        .and_then(|field| field.as_str())
        .unwrap_or("");
    if prefix != want_prefix {
        return Err(BcrError::StripPrefixMismatch {
            want: want_prefix.to_owned(),
            have: prefix.to_owned(),
        });
    }
    let url = value
        .get("url")
        .and_then(|field| field.as_str())
        .unwrap_or("");
    if url != want_url {
        return Err(BcrError::UrlMismatch {
            want: want_url.to_owned(),
            have: url.to_owned(),
        });
    }
    Ok(())
}

#[inline]
pub fn release_remote_error(
    candidate: &candidate::Candidate,
    remote: &str,
    ls_remote: Result<String, GitError>,
) -> Result<String, TagError> {
    let tag = candidate.tag();
    let output = ls_remote.map_err(|source| TagError::RemoteUnreadable {
        tag: tag.clone(),
        remote: remote.to_owned(),
        source,
    })?;
    let sha =
        candidate::remote_tag_commit(&output, &tag).map_err(|source| TagError::RemoteTag {
            remote: remote.to_owned(),
            source,
        })?;
    if sha != candidate.commit() {
        return Err(TagError::RemoteMismatch {
            tag,
            sha,
            commit: candidate.commit().to_owned(),
            remote: remote.to_owned(),
        });
    }
    Ok(sha)
}

#[must_use]
#[inline]
pub fn release_remote_record(
    candidate: &candidate::Candidate,
    remote: &str,
    ls_remote: Result<String, GitError>,
) -> OpRecord {
    let tag = candidate.tag();
    match release_remote_error(candidate, remote, ls_remote) {
        Ok(sha) => OpRecord::new(
            "tag-remote",
            &tag,
            OpState::Validated,
            &format!("remote tag at {sha}"),
        ),
        Err(error) => OpRecord::new("tag-remote", &tag, OpState::Failed, &error.to_string()),
    }
}

#[inline]
pub fn provenance_builder_error(builder: &str) -> Result<(), SbomError> {
    if builder == PROVENANCE_BUILDER_RELEASE {
        return Ok(());
    }
    Err(SbomError::Builder {
        builder: builder.to_owned(),
    })
}

fn basename_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_owned()
}

#[must_use]
#[inline]
pub fn render_bcr_dry_run(module: &str, version: &str, inputs: &[String]) -> String {
    let mut out = String::new();
    out.push_str("bcr: dry run (BCR_DRY_RUN=1); would submit, submitting nothing:\n");
    out.push_str("  module: ");
    out.push_str(module);
    out.push_str("\n  version: ");
    out.push_str(version);
    out.push('\n');
    for input in inputs {
        out.push_str("  input: ");
        out.push_str(&basename_of(input));
        out.push_str(" (");
        out.push_str(input);
        out.push_str(")\n");
    }
    out.push_str(
        "  submit: bcr job in .github/workflows/release-consumer.yml (bazel-contrib/publish-to-bcr)\n",
    );
    out.push_str("  presubmit: bazel test @rules_dx//... (seed host) + BCR presubmit.yml\n");
    out
}

#[inline]
pub fn bcr_run(
    module: &str,
    version: &str,
    inputs: &[String],
    dry_run: bool,
) -> Result<String, BcrError> {
    if module != BCR_WANT_MODULE {
        return Err(BcrError::InvalidModule {
            module: module.to_owned(),
        });
    }
    if !dry_run {
        return Err(BcrError::SubmittedByWorkflow);
    }
    Ok(render_bcr_dry_run(module, version, inputs))
}

#[must_use]
#[inline]
pub fn bcr_submit_record(subject: &str, result: &str, pr_url: &str) -> OpRecord {
    let (state, detail) = match (result, pr_url) {
        ("success", url) if url.starts_with(BCR_PR_PREFIX) => (OpState::Executed, url.to_owned()),
        ("success", _) => (
            OpState::Failed,
            "publish-to-bcr succeeded but reported no BCR pull request".to_owned(),
        ),
        ("skipped", _) => (
            OpState::NotAuthorized,
            "bcr job skipped: repository variable BCR_REGISTRY_FORK is unset".to_owned(),
        ),
        (other, _) => (
            OpState::Failed,
            format!("publish-to-bcr result was '{other}'"),
        ),
    };
    OpRecord::new("bcr-submit", subject, state, &detail)
}

#[must_use]
#[inline]
pub fn render_signing_dry_run(
    identity: &str,
    issuer: &str,
    assets: &[String],
    cosign_version: &str,
    outdir: &Path,
) -> String {
    let mut out = String::new();
    out.push_str("signing: dry run (RELEASE_SIGN_DRY_RUN=1); would sign, publishing nothing:\n");
    writeln!(out, "  trust root: {SIGNING_TRUST_ROOT}").unwrap_or_default();
    writeln!(out, "  identity: {identity}").unwrap_or_default();
    writeln!(out, "  issuer: {issuer}").unwrap_or_default();
    writeln!(out, "  cosign: {cosign_version} (pinned and sha256-checked per deploy/private/release/pins.json)").unwrap_or_default();
    writeln!(
        out,
        "  bundle media type: {SIGNING_BUNDLE_MEDIA_TYPE} (Sigstore bundle v0.3)"
    )
    .unwrap_or_default();
    for asset in assets {
        let base = basename_of(asset);
        let bundle = signing_bundle_for(asset, outdir);
        writeln!(out, "  asset: {base} ({asset})").unwrap_or_default();
        writeln!(
            out,
            "  command: cosign sign-blob --yes --bundle {bundle} {asset}"
        )
        .unwrap_or_default();
        writeln!(
            out,
            "  command: gh attestation create {asset} --bundle {bundle}"
        )
        .unwrap_or_default();
    }
    writeln!(out, "  verify: cosign verify-blob --bundle <bundle> --certificate-identity {identity} --certificate-oidc-issuer {issuer} <binary>").unwrap_or_default();
    out
}

#[inline]
pub fn signing_run(
    identity: &str,
    issuer: &str,
    assets: &[String],
    dry_run: bool,
    pin: &CosignPin<'_>,
    outdir: &Path,
) -> Result<String, SigningError> {
    if assets.is_empty() {
        return Err(SigningError::NoAssets);
    }
    if identity.is_empty() {
        return Err(SigningError::NoIdentity);
    }
    if dry_run {
        return Ok(render_signing_dry_run(
            identity,
            issuer,
            assets,
            pin.version,
            outdir,
        ));
    }
    signing_live(identity, issuer, assets, pin, outdir)
}

fn signing_bundle_for(asset: &str, outdir: &Path) -> String {
    outdir
        .join(format!("{}.bundle", basename_of(asset)))
        .to_string_lossy()
        .into_owned()
}

fn signing_live(
    identity: &str,
    issuer: &str,
    assets: &[String],
    pin: &CosignPin<'_>,
    outdir: &Path,
) -> Result<String, SigningError> {
    check_pin(pin).map_err(SigningError::Pin)?;
    path_io::create_dir_all(outdir).map_err(SigningError::Outdir)?;
    let records = signing_sign_assets(identity, issuer, assets, pin, outdir);
    if let Some(bad) = records
        .iter()
        .find(|record| matches!(record.state, OpState::Failed | OpState::Partial))
    {
        return Err(SigningError::Sign(bad.detail.clone()));
    }
    let mut out = String::new();
    writeln!(
        out,
        "signing: live sign with cosign {} on {SIGNING_TRUST_ROOT}:",
        pin.version
    )
    .unwrap_or_default();
    for record in &records {
        writeln!(out, "  signed: {} (verified)", record.detail).unwrap_or_default();
    }
    Ok(out)
}

#[must_use]
#[inline]
pub fn signing_sign_assets(
    identity: &str,
    issuer: &str,
    assets: &[String],
    pin: &CosignPin<'_>,
    outdir: &Path,
) -> Vec<OpRecord> {
    let mut records = Vec::new();
    for asset in assets {
        let subject = basename_of(asset);
        let bundle = signing_bundle_for(asset, outdir);
        match signing_sign_one(identity, issuer, asset, &bundle, pin) {
            Ok(()) => records.push(OpRecord::new(
                "cosign-sign",
                &subject,
                OpState::Executed,
                &format!("{asset} -> {bundle}"),
            )),
            Err(error) => {
                let state = if records.is_empty() {
                    OpState::Failed
                } else {
                    OpState::Partial
                };
                records.push(OpRecord::new(
                    "cosign-sign",
                    &subject,
                    state,
                    &error.to_string(),
                ));
                break;
            }
        }
    }
    records
}

fn signing_sign_one(
    identity: &str,
    issuer: &str,
    asset: &str,
    bundle: &str,
    pin: &CosignPin<'_>,
) -> Result<(), SigningError> {
    let verify = signing_verify_argv(pin.path, asset, bundle, identity, issuer);
    sign_one(pin, asset, bundle, false, Some(verify)).map_err(SigningError::Cosign)
}

#[must_use]
#[inline]
pub fn render_release_dry_run(tag: &str, approve: &str) -> String {
    let mut out = String::new();
    out.push_str("release: dry run (RELEASE_DRY_RUN=1); would release, publishing nothing:\n");
    writeln!(out, "  tag: {tag}").unwrap_or_default();
    writeln!(
        out,
        "  approve: {approve} (real release needs RELEASE_APPROVE=1 + owner approval)"
    )
    .unwrap_or_default();
    out.push_str("  steps:\n");
    out.push_str(
        "    1. bazel build //deploy/private/release:dx_host_cell //cli/cli:man_pages (this host's release cell)\n",
    );
    out.push_str(
        "    2. bazel build //deploy/private/release:release_artifacts (packaged releasable unit: audit curator plus binary plus man page plus NOTICE plus SBOM/provenance)\n",
    );
    out.push_str(
        "    3. bazel build //deploy/private/release:sbom_demo //deploy/private/release:notice_demo (SPDX-2.3 plus SLSA v1 with subject digest equal to artifact sha256; aggregated NOTICE from the audited inventory, signed alongside the SBOM pair)\n",
    );
    out.push_str(
        "    4. RELEASE_SIGN_DRY_RUN=1 bazel run //deploy/private/release:signing_demo (would-sign cosign + attestation)\n",
    );
    out.push_str(
        "    5. bazel run //cli/cli:github_draft (stages a notes-only draft with --draft --verify-tag, publishes nothing)\n",
    );
    out.push_str(
        "    6. BCR_DRY_RUN=1 bazel run //deploy/private/release:bcr_demo (BCR shape check, submits nothing)\n",
    );
    out.push_str(
        "    7. bazel run //deploy/private/install:dx_verify --binary <dx> --bundle <bundle> --identity <id> --issuer <issuer> --notice <NOTICE> --notice-manifest <manifest> --notice-bundle <NOTICE.bundle> (fail-before-install)\n",
    );
    writeln!(out, "  tag creation: git tag {tag} must already exist in the remote (pushed beforehand with owner approval); this program never creates or pushes tags").unwrap_or_default();
    out.push_str("  publishing: nothing (dry run never tags, releases, submits, or pushes)\n");
    out.push_str("  ceiling: this program never creates or pushes tags\n");
    out
}

#[inline]
pub fn release_candidate(
    tag: &str,
    candidate_commit: Option<&str>,
) -> Result<candidate::Candidate, TagError> {
    let version = tag
        .strip_prefix('v')
        .ok_or_else(|| TagError::NotVPrefixed {
            tag: tag.to_owned(),
        })?;
    let commit = candidate_commit.ok_or_else(|| TagError::NoCommit {
        tag: tag.to_owned(),
    })?;
    candidate::Candidate::new(version, commit).map_err(TagError::Candidate)
}

#[inline]
pub fn release_live_records(
    tag: &str,
    candidate_commit: Option<&str>,
    approve: &str,
    git_state: impl FnOnce() -> Result<GitState, CandidateError>,
) -> Result<Vec<OpRecord>, TagError> {
    if approve != "1" {
        return Err(TagError::NotApproved);
    }
    if tag == "v0.0.0-dryrun" {
        return Err(TagError::PlaceholderTag);
    }
    let candidate = release_candidate(tag, candidate_commit)?;
    let commit = candidate.commit();
    let failed = |detail: String| {
        Ok(vec![OpRecord::new(
            "tag-local",
            tag,
            OpState::Failed,
            &detail,
        )])
    };
    let state = match git_state() {
        Ok(state) => state,
        Err(error) => return failed(error.to_string()),
    };
    if state.tree_dirty {
        return failed("release: tree is dirty; release requires a clean tree".to_owned());
    }
    if state.head != commit {
        return failed(format!(
            "release: HEAD is {}, candidate is {commit}; check out the candidate commit",
            state.head
        ));
    }
    let Some(tag_commit) = state.tag_commit else {
        return failed(format!(
            "release: local tag {tag} missing; push it beforehand with owner approval (this program never creates tags)"
        ));
    };
    if tag_commit != commit {
        return failed(format!(
            "release: local tag {tag} points at {tag_commit}, candidate is {commit}"
        ));
    }
    Ok(vec![OpRecord::new(
        "tag-local",
        tag,
        OpState::Validated,
        &format!("clean tree, HEAD and local tag at {commit}"),
    )])
}

#[inline]
pub fn release_run(
    tag: &str,
    candidate_commit: Option<&str>,
    approve: &str,
    dry_run: bool,
    git_state: impl FnOnce() -> Result<GitState, CandidateError>,
) -> Result<String, TagError> {
    if dry_run {
        return Ok(render_release_dry_run(tag, approve));
    }
    let records = release_live_records(tag, candidate_commit, approve, git_state)?;
    Ok(render_ledger(&records))
}

#[inline]
pub fn sbom_verify_files(
    artifact: &Path,
    spdx_path: &Path,
    prov: &Path,
    builder: &str,
) -> Result<String, SbomError> {
    let digest = sha256_of(artifact)?;
    let base = basename(artifact)?;
    let spdx_text = path_io::read_to_string(spdx_path)?;
    let prov_text = path_io::read_to_string(prov)?;
    let document: SpdxDocument = serde_json::from_str(&spdx_text).map_err(SbomError::SpdxJson)?;
    spdx::document_error(&document, &base, &digest).map_err(SbomError::Spdx)?;
    let statement: provenance::Statement =
        serde_json::from_str(&prov_text).map_err(SbomError::ProvenanceJson)?;
    provenance::statement_error(&statement, &base, &digest, builder)
        .map_err(SbomError::Provenance)?;
    Ok(format!("sbom OK: SPDX-2.3 + SLSA v1 bind {digest}\n"))
}

#[inline]
#[must_use]
pub fn workspace_dir(env: &Env) -> Option<PathBuf> {
    env.var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

#[cfg(test)]
#[path = "release_lib_tests/mod.rs"]
mod tests;
