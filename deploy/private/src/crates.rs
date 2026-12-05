use crate::api_compat::{
    ApiCheckError, ApiCheckMode, Baseline, Outcome, changes_or_failure, conclude, export_git_dir,
    fetch, fetch_to, latest_published, previous_git_tag, workspace_dir,
};
use crate::run;
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, deploy_build_mode, env_or_empty, exit_text,
    placeholder_refusal, resolve_version, run_publish, scrubbed_command,
};
use crate::stage::{
    StageError, package_relative_paths, render_json, stage_mapped, tempfile_stage_dir,
};
use alloc::fmt;
use core::error::Error;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_ecosystems::Ecosystem;
use dx_process::capture::RunError;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::fs::File;
use std::io;
use std::io::Write as _;
use std::path::Path;
use std::path::PathBuf;

pub(crate) const CRATES_GATE: OwnerGate = OwnerGate {
    tool: "crates_deploy",
    action: "publish",
    credentials: &["CRATES_API_TOKEN"],
    approved: "CRATES_PUBLISH_APPROVED",
};

const CARGO_CHILD_ENV_EXTRA: &[&str] = &["CARGO_HOME", "RUSTUP_HOME"];

const CARGO_FAILURE_LINES: usize = 40;

pub(crate) const CRATES_INDEX: &str = "https://index.crates.io";
pub(crate) const CRATES_DL: &str = "https://static.crates.io/crates";
const CRATES_FETCH_LIMIT: u64 = 64 << 20;

/// Why a crates deploy failed.
#[non_exhaustive]
#[derive(Debug)]
pub(crate) enum CratesError {
    /// The API compatibility check failed.
    ApiCheck(ApiCheckError),
    /// The baseline could not be exported for the API check.
    BaselineExport(ApiCheckError),
    /// A cargo command failed.
    CargoFailed {
        /// The cargo command that failed.
        command: &'static str,
        /// Exit status text.
        status: String,
        /// Output lines from cargo.
        lines: Vec<String>,
    },
    /// A crate file does not match its index checksum.
    ChecksumMismatch {
        /// The crate file.
        file_name: String,
        /// Checksum the index lists.
        expected: String,
        /// Checksum of the file.
        got: String,
    },
    /// Fetching the published crate failed.
    Fetch(ApiCheckError),
    /// A crate archive holds a member that does not belong to it.
    ForeignMember {
        /// The crate file.
        file_name: String,
        /// The offending member.
        member: String,
        /// Why the member is refused.
        reason: &'static str,
    },
    /// A file is not a valid crate.
    InvalidCrate {
        /// The crate file.
        file_name: String,
        /// The read error.
        source: io::Error,
    },
    /// A file operation failed.
    Io(PathIoError),
    /// The manifest name differs from the target.
    NameMismatch {
        /// Name found in the manifest.
        found: Option<String>,
        /// Name the target expects.
        target: String,
    },
    /// The crate has no manifest.
    NoManifest,
    /// The registry does not list the version.
    NotPublished {
        /// Crate name.
        name: String,
        /// Release version.
        version: String,
    },
    /// The crate paths could not be resolved.
    Paths(io::Error),
    /// The deploy was refused with a message.
    Refused(String),
    /// A child process failed.
    Run(RunError),
    /// Staging failed.
    Stage(StageError),
    /// The staged crate has no manifest.
    StagedNoManifest,
    /// A temporary directory could not be made.
    TempDir(io::Error),
}

impl fmt::Display for CratesError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Paths(ref source) | Self::TempDir(ref source) => {
                write!(f, "crates_deploy: {source}")
            }
            Self::Stage(ref source) => write!(f, "crates_deploy: {source}"),
            Self::NoManifest => write!(
                f,
                "crates_deploy: crate has no {}; refusing",
                manifest_name()
            ),
            Self::StagedNoManifest => write!(
                f,
                "crates_deploy: staged crate is missing {}; refusing",
                manifest_name()
            ),
            Self::NameMismatch {
                ref found,
                ref target,
            } => write!(
                f,
                "crates_deploy: {} is {}, target is {target}; refusing",
                manifest_name(),
                found.as_deref().unwrap_or("(not a plain value)")
            ),
            Self::Refused(ref message) => f.write_str(message),
            Self::Io(ref source) => write!(f, "crates_deploy: {source}"),
            Self::Run(ref source) => write!(f, "crates_deploy: {source}"),
            Self::CargoFailed {
                command,
                ref status,
                ref lines,
            } => {
                write!(f, "crates_deploy: {command} failed with {status}")?;
                for line in lines {
                    write!(f, "\ncargo: {line}")?;
                }
                Ok(())
            }
            Self::BaselineExport(ref source) => write!(f, "crates_deploy: api compat: {source}"),
            Self::ApiCheck(ref source) => write!(f, "{source}"),
            Self::NotPublished {
                ref name,
                ref version,
            } => {
                write!(f, "crates_deploy: crates.io does not list {name} {version}")
            }
            Self::ChecksumMismatch {
                ref file_name,
                ref expected,
                ref got,
            } => write!(
                f,
                "crates_deploy: {file_name} has sha256 {got}, the index lists {expected}; refusing"
            ),
            Self::ForeignMember {
                ref file_name,
                ref member,
                reason,
            } => write!(
                f,
                "crates_deploy: {file_name} member {member} {reason}; refusing"
            ),
            Self::Fetch(ref source) => write!(f, "crates_deploy: {source}"),
            Self::InvalidCrate {
                ref file_name,
                ref source,
            } => {
                write!(
                    f,
                    "crates_deploy: {file_name} is not a valid crate: {source}"
                )
            }
        }
    }
}

impl Error for CratesError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Paths(ref source) | Self::TempDir(ref source) => Some(source),
            Self::Stage(ref source) => Some(source),
            Self::Io(ref source) => Some(source),
            Self::Run(ref source) => Some(source),
            Self::BaselineExport(ref source)
            | Self::ApiCheck(ref source)
            | Self::Fetch(ref source) => Some(source),
            Self::InvalidCrate {
                ref source,
                file_name: _,
            } => Some(source),
            Self::NoManifest
            | Self::StagedNoManifest
            | Self::NameMismatch {
                found: _,
                target: _,
            }
            | Self::Refused(_)
            | Self::CargoFailed {
                command: _,
                status: _,
                lines: _,
            }
            | Self::NotPublished {
                name: _,
                version: _,
            }
            | Self::ChecksumMismatch {
                file_name: _,
                expected: _,
                got: _,
            }
            | Self::ForeignMember {
                file_name: _,
                member: _,
                reason: _,
            } => None,
        }
    }
}

/// Inputs of the crates API check.
#[derive(Debug)]
#[non_exhaustive]
pub(crate) struct CratesApiCheck<'src> {
    /// Baseline to compare against.
    pub api_baseline: &'src str,
    /// API compatibility rule set.
    pub api_compat: &'src str,
    /// Runfile path of cargo.
    pub cargo_rloc: &'src str,
    /// Crate directory.
    pub crate_dir: &'src str,
    /// Runfile path of rustc.
    pub rustc_rloc: &'src str,
    /// Runfile path of rustdoc.
    pub rustdoc_rloc: &'src str,
    /// Runfile path of cargo-semver-checks.
    pub semver_checks_rloc: &'src str,
}

fn manifest_name() -> &'static str {
    Ecosystem::Cargo.manifest_name()
}

pub(crate) fn crates_package_paths(crate_files: &[PathBuf]) -> io::Result<Vec<(PathBuf, String)>> {
    if crate_files.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "crates vendor: need at least one crate source file",
        ));
    }
    package_relative_paths(crate_files, manifest_name(), "crates vendor")
}

pub(crate) fn crates_build_vendor(
    crate_files: &[PathBuf],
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
            dx_atomic_fs::copy_atomic(src, &dest)?;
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
    let checksum_body = render_json(&serde_json::json!({
        "files": serde_json::Value::Object(files),
        "package": package_digest,
    }))?;
    fs::write(
        vendor_dir.join(".cargo-checksum.json"),
        checksum_body.as_bytes(),
    )?;
    let index_body = render_json(&serde_json::json!({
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

fn env_pairs(env: &[(String, String)]) -> Vec<(&str, &str)> {
    env.iter()
        .map(|key_row| {
            let (ref key, ref value) = *key_row;
            (key.as_str(), value.as_str())
        })
        .collect()
}

fn cargo_toolchain_env(
    run: &DeployRun,
    cargo_rloc: &str,
    rustc_rloc: &str,
    rustdoc_rloc: &str,
) -> Option<(PathBuf, Vec<(String, String)>)> {
    let cargo = run.resolve(cargo_rloc)?;
    let rustc = run.resolve(rustc_rloc)?;
    let rustdoc = run.resolve(rustdoc_rloc)?;
    let mut dirs: Vec<PathBuf> = Vec::new();
    for tool in [&cargo, &rustc, &rustdoc] {
        if let Some(dir) = tool.parent()
            && !dirs.iter().any(|seen| seen == dir)
        {
            dirs.push(dir.to_path_buf());
        }
    }
    dirs.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let path = env::join_paths(dirs).ok()?;
    let text = |p: &Path| p.to_string_lossy().into_owned();
    let env = vec![
        ("CARGO".to_owned(), text(&cargo)),
        ("RUSTC".to_owned(), text(&rustc)),
        ("RUSTDOC".to_owned(), text(&rustdoc)),
        ("PATH".to_owned(), path.to_string_lossy().into_owned()),
    ];
    Some((cargo, env))
}

fn crates_publish_staged(
    program: &Path,
    env: &[(String, String)],
    files: &[PathBuf],
    staging: &Path,
    crate_name: &str,
    version: &str,
    token: &str,
) -> Result<(), CratesError> {
    let mapped = crates_package_paths(files).map_err(CratesError::Paths)?;
    stage_mapped(&mapped, staging).map_err(CratesError::Stage)?;
    let manifest = staging.join(manifest_name());
    if !manifest.is_file() {
        return Err(CratesError::StagedNoManifest);
    }
    let text = fs::read_to_string(&manifest).unwrap_or_default();
    let _unused15 = manifest_version(&text, crate_name, version)?;
    cargo_publish(program, env, &manifest, token)
}

fn cargo_publish(
    program: &Path,
    env: &[(String, String)],
    manifest: &Path,
    token: &str,
) -> Result<(), CratesError> {
    let mut extra = env_pairs(env);
    extra.push(("CARGO_REGISTRY_TOKEN", token));
    let mut cmd = scrubbed_command(
        program,
        &[PUBLISH_CHILD_ENV_KEEP, CARGO_CHILD_ENV_EXTRA],
        &extra,
    );
    let _unused14 = cmd.arg("publish").arg("--manifest-path").arg(manifest);
    let output = run_publish(&mut cmd).map_err(CratesError::Run)?;
    if output.success() {
        return Ok(());
    }
    Err(CratesError::CargoFailed {
        command: "cargo publish",
        status: exit_text(&output),
        lines: cargo_failure_lines(&output.stderr, token),
    })
}

fn cargo_failure_lines(stderr: &[u8], token: &str) -> Vec<String> {
    let text = String::from_utf8_lossy(stderr);
    let text_next = if token.is_empty() {
        text.into_owned()
    } else {
        text.replace(token, "[redacted]")
    };
    run::tail_lines(text_next.lines(), CARGO_FAILURE_LINES)
}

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

fn manifest_version(text: &str, crate_name: &str, version: &str) -> Result<String, CratesError> {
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
    files: &[PathBuf],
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

fn crates_package_check(
    program: &Path,
    env: &[(String, String)],
    mapped: &[(PathBuf, String)],
) -> Result<(), CratesError> {
    let staging = tempfile_stage_dir("crates-check-").map_err(CratesError::TempDir)?;
    let checked = stage_mapped(mapped, &staging)
        .map_err(CratesError::Stage)
        .and_then(|()| cargo_package_list(program, env, &staging.join(manifest_name())));
    dx_atomic_fs::discard_dir(&staging);
    checked
}

fn cargo_package_list(
    program: &Path,
    env: &[(String, String)],
    manifest: &Path,
) -> Result<(), CratesError> {
    let mut cmd = scrubbed_command(
        program,
        &[PUBLISH_CHILD_ENV_KEEP, CARGO_CHILD_ENV_EXTRA],
        &env_pairs(env),
    );
    let _unused13 = cmd
        .args([
            "package",
            "--list",
            "--offline",
            "--allow-dirty",
            "--manifest-path",
        ])
        .arg(manifest);
    let output = run_publish(&mut cmd).map_err(CratesError::Run)?;
    if output.success() {
        return Ok(());
    }
    Err(CratesError::CargoFailed {
        command: "cargo package --list",
        status: exit_text(&output),
        lines: cargo_failure_lines(&output.stderr, ""),
    })
}

fn index_path(name: &str) -> String {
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

fn published_below(crate_name: &str, next: &str) -> Result<Option<String>, ApiCheckError> {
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

fn semver_changes(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("--- failure "))
        .map(|line| line.trim_end_matches(" ---").to_owned())
        .collect()
}

fn crates_api_check(
    program: &Path,
    env: &[(String, String)],
    mapped: &[(PathBuf, String)],
    version: &str,
    crate_name: &str,
    baseline: Baseline,
    crate_dir: &str,
) -> Result<Outcome, CratesError> {
    let mut export_dir = None;
    let (previous, baseline_args) = if baseline == Baseline::Git {
        let tag = match previous_git_tag(&workspace_dir(), version) {
            Ok(Some(tag)) => tag,
            Ok(None) => return Ok(Outcome::FirstRelease),
            Err(error) => return Ok(Outcome::Skipped(error.to_string())),
        };
        let dest = tempfile_stage_dir("crates-api-base-").map_err(CratesError::TempDir)?;
        match export_git_dir(&workspace_dir(), crate_dir, &tag, &dest, manifest_name()) {
            Ok(true) => {}
            Ok(false) => {
                dx_atomic_fs::discard_dir(&dest);
                return Ok(Outcome::Skipped(format!(
                    "no {} at {crate_dir} in {tag}",
                    manifest_name()
                )));
            }
            Err(error) => {
                dx_atomic_fs::discard_dir(&dest);
                return Err(CratesError::BaselineExport(error));
            }
        }
        let root = dest.display().to_string();
        export_dir = Some(dest);
        (
            tag.trim_start_matches('v').to_owned(),
            vec!["--baseline-root".to_owned(), root],
        )
    } else {
        match published_below(crate_name, version) {
            Ok(Some(published)) => (
                published.clone(),
                vec!["--baseline-version".to_owned(), published],
            ),
            Ok(None) => return Ok(Outcome::FirstRelease),
            Err(error) => return Ok(Outcome::Skipped(error.to_string())),
        }
    };
    let staging = match tempfile_stage_dir("crates-api-") {
        Ok(dir) => dir,
        Err(error) => {
            if let Some(ref dir) = export_dir {
                dx_atomic_fs::discard_dir(dir);
            }
            return Err(CratesError::TempDir(error));
        }
    };
    let ran = stage_mapped(mapped, &staging)
        .map_err(CratesError::Stage)
        .and_then(|()| {
            let mut cmd = scrubbed_command(
                program,
                &[PUBLISH_CHILD_ENV_KEEP, CARGO_CHILD_ENV_EXTRA],
                &env_pairs(env),
            );
            let _unused11 = cmd
                .args(["semver-checks", "check-release", "--manifest-path"])
                .arg(staging.join(manifest_name()))
                .args(&baseline_args);
            run_publish(&mut cmd).map_err(CratesError::Run)
        });
    dx_atomic_fs::discard_dir(&staging);
    if let Some(ref dir) = export_dir {
        dx_atomic_fs::discard_dir(dir);
    }
    let output = ran?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let changes = if output.success() {
        Vec::new()
    } else {
        changes_or_failure(semver_changes(&text), false, "cargo-semver-checks", &text)
    };
    Ok(Outcome::Compared { previous, changes })
}

fn crates_api_report(
    semver_checks: Option<&Path>,
    env: &[(String, String)],
    mapped: &[(PathBuf, String)],
    (crate_name, version): (&str, &str),
    (mode, baseline): (ApiCheckMode, Baseline),
    crate_dir: &str,
) -> Result<(), CratesError> {
    if mode == ApiCheckMode::Off {
        return Ok(());
    }
    let outcome = match semver_checks {
        Some(program) => crates_api_check(
            program, env, mapped, version, crate_name, baseline, crate_dir,
        )?,
        None => Outcome::Skipped("cargo-semver-checks is not available".to_owned()),
    };
    conclude("crates_deploy", mode, version, outcome).map_err(CratesError::ApiCheck)
}

#[cfg(test)]
pub(crate) fn crates_main(
    crate_rlocs: &[String],
    crate_name: &str,
    version: &str,
    argv: &[String],
) -> i32 {
    crates_main_checked(
        crate_rlocs,
        crate_name,
        version,
        &CratesApiCheck {
            api_compat: "off",
            api_baseline: "registry",
            semver_checks_rloc: "",
            crate_dir: "",
            cargo_rloc: "",
            rustc_rloc: "",
            rustdoc_rloc: "",
        },
        argv,
    )
}

pub(crate) fn crates_main_checked(
    crate_rlocs: &[String],
    crate_name: &str,
    version: &str,
    api: &CratesApiCheck<'_>,
    argv: &[String],
) -> i32 {
    let CratesApiCheck {
        api_compat,
        api_baseline,
        semver_checks_rloc,
        crate_dir,
        cargo_rloc,
        rustc_rloc,
        rustdoc_rloc,
    } = *api;
    let Some(run) = DeployRun::start(
        "crates_deploy",
        "the vendor tree is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let mut files = Vec::new();
    for rloc in crate_rlocs.iter().filter(|item| !item.is_empty()) {
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        files.push(path);
    }
    let version_inner = match crates_version(&files, crate_name, version) {
        Ok(version_next) => version_next,
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            return 1;
        }
    };
    let version_ref = version_inner.as_str();
    let (Some(mode), Some(baseline)) = (
        ApiCheckMode::parse(api_compat),
        Baseline::parse(api_baseline),
    ) else {
        drop(writeln!(
            io::stderr(),
            "crates_deploy: invalid api_compat '{api_compat}' or api_baseline '{api_baseline}'"
        ));
        return 1;
    };
    let semver_checks = if semver_checks_rloc.is_empty() {
        None
    } else {
        run.resolve(semver_checks_rloc)
    };
    let toolchain = if [cargo_rloc, rustc_rloc, rustdoc_rloc]
        .iter()
        .all(|rloc| rloc.is_empty())
    {
        None
    } else {
        let Some(found) = cargo_toolchain_env(&run, cargo_rloc, rustc_rloc, rustdoc_rloc) else {
            return 1;
        };
        Some(found)
    };
    let cargo_env: &[(String, String)] = toolchain.as_ref().map_or(&[], |env_row| {
        let (_, ref env) = *env_row;
        env.as_slice()
    });
    let live = OwnerGate::requested(env_or_empty);
    let checked = crates_package_paths(&files)
        .map_err(CratesError::Paths)
        .and_then(|mapped| {
            crates_api_report(
                semver_checks.as_deref(),
                cargo_env,
                &mapped,
                (crate_name, version_ref),
                (mode, baseline),
                crate_dir,
            )?;
            if live {
                return Ok(());
            }
            if let Some((ref cargo, ref env)) = toolchain {
                crates_package_check(cargo, env, &mapped)
            } else {
                drop(writeln!(
                    io::stdout(),
                    "crates_deploy: no pinned cargo toolchain; skipped cargo package --list check"
                ));
                Ok(())
            }
        });
    if let Err(message) = checked {
        drop(writeln!(io::stderr(), "{message}"));
        return 1;
    }
    if live {
        if env::var("CRATES_ALLOW_DIRTY").unwrap_or_default() == "1" {
            drop(writeln!(
                io::stderr(),
                "crates_deploy: --allow-dirty rejected by default; publish from a clean tree instead"
            ));
            return 1;
        }
        if let Some(error) = placeholder_refusal("crates_deploy", version_ref) {
            drop(writeln!(io::stderr(), "{error}"));
            return 1;
        }
        let secrets = match CRATES_GATE.authorize(env_or_empty) {
            Ok(secrets) => secrets,
            Err(error) => {
                drop(writeln!(io::stderr(), "{error}"));
                return 1;
            }
        };
        let Some((ref cargo, ref cargo_env_next)) = toolchain else {
            drop(writeln!(
                io::stderr(),
                "crates_deploy: the deploy config pins no cargo toolchain"
            ));
            return 1;
        };
        let staging = match tempfile_stage_dir("crates-publish-") {
            Ok(dir) => dir,
            Err(error) => {
                drop(writeln!(io::stderr(), "crates_deploy: {error}"));
                return 1;
            }
        };
        let published = crates_publish_staged(
            cargo,
            cargo_env_next,
            &files,
            &staging,
            crate_name,
            version_ref,
            secrets.get("CRATES_API_TOKEN"),
        );
        dx_atomic_fs::discard_dir(&staging);
        match published {
            Ok(()) => {
                drop(writeln!(
                    io::stdout(),
                    "crates_deploy: published {crate_name} {version_ref}"
                ));
                return 0;
            }
            Err(message) => {
                drop(writeln!(io::stderr(), "{message}"));
                return 1;
            }
        }
    }
    match crates_build_vendor(&files, outdir, crate_name, version_ref) {
        Ok(house) => {
            let build_mode = deploy_build_mode();
            drop(writeln!(
                io::stdout(),
                "crates_deploy: staged {crate_name} {version_ref} (build_mode: {build_mode})"
            ));
            drop(writeln!(
                io::stdout(),
                "  vendor: {}",
                house.join("vendor").join(crate_name).display()
            ));
            drop(writeln!(
                io::stdout(),
                "  registry: {}",
                house
                    .join("registry")
                    .join(crate_name)
                    .join(version_ref)
                    .display()
            ));
            0
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "crates_deploy: {error}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::basename;
    use crate::stage::resolve_runfile;
    use crate::test_support::*;
    use alloc::collections::BTreeMap;
    use core::slice;
    use std::process::Command;

    #[cfg(unix)]
    const DEMO_MANIFEST: &str =
        "[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n";

    #[test]
    fn manifest_must_match_target() {
        let ok = "[package]\nname = \"demo\"\nversion = \"1.2.3\" # x\n[dependencies]\nname = \"other\"\n";
        assert_eq!(
            manifest_version(ok, "demo", "1.2.3").expect("matches"),
            "1.2.3"
        );
        assert_eq!(manifest_version(ok, "demo", "").expect("reads"), "1.2.3");
        let wrong_name = manifest_version(ok, "other", "").expect_err("name refused");
        assert!(
            matches!(&wrong_name, CratesError::NameMismatch { found: Some(found), target }
            if found == "demo" && target == "other")
        );
        assert_eq!(
            wrong_name.to_string(),
            format!(
                "crates_deploy: {} is demo, target is other; refusing",
                manifest_name()
            )
        );
        let mismatch = manifest_version(ok, "demo", "2.0.0").expect_err("version refused");
        assert!(matches!(mismatch, CratesError::Refused(_)));
        assert!(
            mismatch
                .to_string()
                .contains("declares version 1.2.3, BUILD declares 2.0.0")
        );
        let workspace = "[package]\nname = \"demo\"\nversion.workspace = true\n";
        let _failure = manifest_version(workspace, "demo", "").expect_err("expected an error");
        let _failure_1012 = manifest_version("", "demo", "").expect_err("expected an error");
    }

    #[test]
    fn crates_vendor_builds_checksums() {
        let scratch = scratch_dir();
        let manifest = scratch.path().join(manifest_name());
        fs::write(
            &manifest,
            b"[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\n",
        )
        .expect("write manifest");
        let source = scratch.path().join("lib.rs");
        fs::write(&source, b"pub fn hello() -> &str { \"hello\" }\n").expect("write src");
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let files = vec![manifest, source];
        let house = crates_build_vendor(&files, &outdir, "crates_demo", "0.0.0").expect("vendor");
        let checksum = fs::read_to_string(
            house
                .join("vendor")
                .join("crates_demo")
                .join(".cargo-checksum.json"),
        )
        .expect("checksum");
        let pairs = files
            .iter()
            .map(|src| {
                (
                    basename(src).expect("base"),
                    dx_digest::sha256_file_hex(src).expect("hex"),
                )
            })
            .collect::<BTreeMap<_, _>>();
        assert!(checksum.ends_with('\n'));
        let parsed: serde_json::Value = serde_json::from_str(&checksum).expect("checksum parses");
        let want_files = serde_json::json!({
            manifest_name(): pairs[manifest_name()],
            "lib.rs": pairs["lib.rs"],
        });
        assert_eq!(parsed["files"], want_files);
        let package = parsed["package"].as_str().expect("package");
        assert_eq!(package.len(), 64);
        assert!(package.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let index = fs::read_to_string(
            house
                .join("registry")
                .join("crates_demo")
                .join("0.0.0")
                .join("index.json"),
        )
        .expect("index");
        assert!(index.ends_with('\n'));
        let index_checked: serde_json::Value = serde_json::from_str(&index).expect("index parses");
        assert_eq!(index_checked["name"], "crates_demo");
        assert_eq!(index_checked["version"], "0.0.0");
        assert_eq!(index_checked["files"][0]["name"], manifest_name());
        assert_eq!(
            index_checked["files"][0]["sha256"],
            pairs[manifest_name()].as_str()
        );
        let _failure = crates_build_vendor(&[], &outdir, "crates_demo", "0.0.0")
            .expect_err("expected an error");
    }

    #[test]
    fn stage_mapped_copies_and_verifies_each_file() {
        let scratch = scratch_dir();
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let mapped = crates_package_paths(&files).expect("paths");
        let staging = scratch.path().join("staging");
        stage_mapped(&mapped, &staging).expect("stage");
        for src_row in &mapped {
            let (ref src, ref rel) = *src_row;
            assert_eq!(
                fs::read(staging.join(rel)).expect("staged"),
                fs::read(src).expect("source"),
            );
        }
        let source = scratch.path().join("missing.rs");
        let missing = vec![(source.clone(), "missing.rs".to_owned())];
        let error = stage_mapped(&missing, &staging).expect_err("missing source");
        assert_eq!(error.path, source);
        assert_eq!(
            error.to_string(),
            format!("cannot stage {}", source.display())
        );
    }

    #[test]
    fn crates_version_reports_an_unreadable_manifest() {
        let scratch = scratch_dir();
        let manifest = scratch.path().join(format!("pkg/{}", manifest_name()));
        let error =
            crates_version(slice::from_ref(&manifest), "crates_demo", "").expect_err("unreadable");
        assert!(matches!(&error, CratesError::Io(source) if source.path() == manifest));
        assert!(
            error.to_string().starts_with(&format!(
                "crates_deploy: cannot read {}",
                manifest.display()
            )),
            "{error}"
        );
    }

    #[test]
    fn crates_publish_staged_failure_is_reported_for_caller_cleanup() {
        let scratch = scratch_dir();
        let staging = scratch.path().join("crates-publish-x");
        let missing = vec![scratch.path().join(format!("missing/{}", manifest_name()))];
        let error = crates_publish_staged(
            Path::new("cargo"),
            &[],
            &missing,
            &staging,
            "crates_demo",
            "0.0.0",
            "t",
        )
        .expect_err("stage fails");
        assert!(matches!(error, CratesError::Stage(_)));
        assert!(
            error
                .to_string()
                .starts_with("crates_deploy: cannot stage ")
        );
    }

    fn nested_crate(root: &Path) -> Vec<PathBuf> {
        vec![
            write_crate_file(
                root,
                manifest_name(),
                "[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
            ),
            write_crate_file(root, "src/lib.rs", "pub mod parser;\npub mod lexer;\n"),
            write_crate_file(root, "src/parser/mod.rs", "pub fn parse() -> u8 { 1 }\n"),
            write_crate_file(root, "src/lexer/mod.rs", "pub fn lex() -> u8 { 2 }\n"),
        ]
    }

    #[test]
    fn crates_vendor_preserves_package_paths() {
        let scratch = scratch_dir();
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let outdir = scratch.path().join("out");
        let house = crates_build_vendor(&files, &outdir, "crates_demo", "0.0.0").expect("vendor");
        for base in [
            house.join("vendor/crates_demo"),
            house.join("registry/crates_demo/0.0.0"),
        ] {
            for rel in [
                manifest_name(),
                "src/lib.rs",
                "src/parser/mod.rs",
                "src/lexer/mod.rs",
            ] {
                assert!(base.join(rel).is_file(), "{}", base.join(rel).display());
            }
        }
        let checksum = fs::read_to_string(house.join("vendor/crates_demo/.cargo-checksum.json"))
            .expect("checksum");
        assert!(checksum.contains("\"src/parser/mod.rs\""), "{checksum}");
        assert!(checksum.contains("\"src/lexer/mod.rs\""), "{checksum}");
    }

    #[test]
    fn crates_vendor_keeps_explicit_manifest_paths() {
        let scratch = scratch_dir();
        let root = scratch.path().join("in");
        let files = vec![
            write_crate_file(
                &root,
                manifest_name(),
                "[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\n[lib]\npath = \"custom/entry.rs\"\n",
            ),
            write_crate_file(&root, "custom/entry.rs", "pub fn hello() {}\n"),
        ];
        let house =
            crates_build_vendor(&files, &scratch.path().join("out"), "crates_demo", "0.0.0")
                .expect("vendor");
        assert!(house.join("vendor/crates_demo/custom/entry.rs").is_file());
    }

    #[test]
    fn crates_package_paths_reject_collisions_and_escapes() {
        let scratch = scratch_dir();
        let root = scratch.path().join("in");
        let manifest = write_crate_file(&root, manifest_name(), "[package]\n");
        let outside = write_crate_file(scratch.path(), "other/lib.rs", "");
        let error = crates_package_paths(&[manifest.clone(), outside]).expect_err("outside");
        assert!(
            error.to_string().contains("outside the package root"),
            "{error}"
        );
        let dotdot = root.join("src/../lib.rs");
        let _unused10 = write_crate_file(&root, "lib.rs", "");
        let error_3 = crates_package_paths(&[manifest.clone(), dotdot]).expect_err("dotdot");
        assert!(
            error_3.to_string().contains("unsafe package path"),
            "{error_3}"
        );
        let error_2 =
            crates_package_paths(&[manifest.clone(), root.join("lib.rs"), root.join("lib.rs")])
                .expect_err("dup");
        assert!(error_2.to_string().contains("path collision"), "{error_2}");
        let file = write_crate_file(&root, "src", "");
        let nested = write_crate_file(&root, "src_dir/x.rs", "");
        let _success =
            crates_package_paths(&[manifest.clone(), file, nested]).expect("expected success");
        let file_path = root.join("src");
        let child = root.join("src/lib.rs");
        let error_owned =
            crates_package_paths(&[manifest, file_path, child]).expect_err("file+dir");
        assert!(
            error_owned
                .to_string()
                .contains("both a file and a directory"),
            "{error_owned}"
        );
        let error_inner = crates_package_paths(&[write_crate_file(&root, "lib.rs", "")])
            .expect_err("no manifest");
        assert!(
            error_inner
                .to_string()
                .contains(&format!("no {}", manifest_name())),
            "{error_inner}"
        );
        let error_next = crates_package_paths(&[
            write_crate_file(&root, &format!("a/{}", manifest_name()), ""),
            write_crate_file(&root, &format!("b/{}", manifest_name()), ""),
        ])
        .expect_err("ambiguous");
        assert!(
            error_next.to_string().contains("ambiguous package root"),
            "{error_next}"
        );
    }

    #[test]
    fn cargo_failure_lines_keep_last_lines_and_hide_token() {
        let stderr: String = (1i32..=50i32).fold(String::new(), |mut text, n| {
            text.push_str("line ");
            text.push_str(&n.to_string());
            text.push_str(" s3cret\n");
            text
        });
        let lines = cargo_failure_lines(stderr.as_bytes(), "s3cret");
        assert_eq!(lines.len(), 40);
        assert_eq!(lines[0], "line 11 [redacted]");
        assert_eq!(lines[39], "line 50 [redacted]");
    }

    #[cfg(unix)]
    #[test]
    fn cargo_publish_shows_cargo_reason() {
        let scratch = scratch_dir();
        let fake = scratch.path().join("cargo");
        dx_testing::executable_script(
            &fake,
            "#!/bin/sh\necho 'error: crate version 0.0.0 is already uploaded' >&2\necho \"token $CARGO_REGISTRY_TOKEN\" >&2\nexit 101\n",
        );
        let error = cargo_publish(&fake, &[], &scratch.path().join(manifest_name()), "s3cret")
            .expect_err("publish fails");
        assert!(matches!(
            error,
            CratesError::CargoFailed {
                command: "cargo publish",
                status: _,
                lines: _
            }
        ));
        assert!(!format!("{error:?}").contains("s3cret"));
        let message = error.to_string();
        assert!(
            message.contains("cargo publish failed with exit status: 101"),
            "{message}"
        );
        assert!(
            message.contains("\ncargo: error: crate version 0.0.0 is already uploaded"),
            "{message}"
        );
        assert!(message.contains("\ncargo: token [redacted]"), "{message}");
        assert!(!message.contains("s3cret"), "{message}");
    }

    #[cfg(unix)]
    #[test]
    fn package_check_fails_with_cargo_message() {
        let scratch = scratch_dir();
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let mapped = crates_package_paths(&files).expect("paths");
        let fake = scratch.path().join("cargo");
        dx_testing::executable_script(
            &fake,
            "#!/bin/sh\necho 'error: no license or license-file' >&2\nexit 101\n",
        );
        let error = crates_package_check(&fake, &[], &mapped).expect_err("rejected");
        assert!(matches!(
            error,
            CratesError::CargoFailed {
                command: "cargo package --list",
                status: _,
                lines: _
            }
        ));
        let message = error.to_string();
        assert!(
            message.contains("cargo: error: no license or license-file"),
            "{message}"
        );
        fs::write(&fake, "#!/bin/sh\nexit 0\n").expect("rewrite");
        crates_package_check(&fake, &[], &mapped).expect("expected success");
    }

    #[test]
    fn crates_vendor_builds_with_cargo_consumer() {
        let tool = |var: &str| {
            resolve_runfile(&env::var(var).unwrap_or_default())
                .unwrap_or_else(|error| panic!("{var}: {error}"))
        };
        let cargo = tool("DX_TEST_CARGO");
        let rustc = tool("DX_TEST_RUSTC");
        let rustdoc = tool("DX_TEST_RUSTDOC");
        let mut dirs: Vec<PathBuf> = Vec::new();
        for bin in [&cargo, &rustc, &rustdoc] {
            let dir = bin.parent().expect("tool dir").to_path_buf();
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        if let Some(old) = env::var_os("PATH") {
            dirs.extend(env::split_paths(&old));
        }
        let path = env::join_paths(dirs).expect("PATH");
        let std_dir = env::var("DX_TEST_RUST_STDLIB")
            .unwrap_or_default()
            .split(' ')
            .filter_map(|rloc| resolve_runfile(rloc).ok())
            .find(|file| {
                file.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("libstd-") && name.ends_with(".rlib"))
            })
            .and_then(|file| file.parent().map(Path::to_path_buf))
            .expect("the hermetic standard library");
        let scratch = scratch_dir();
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let house =
            crates_build_vendor(&files, &scratch.path().join("out"), "crates_demo", "0.0.0")
                .expect("vendor");
        let consumer = scratch.path().join("consumer");
        let _unused9 = write_crate_file(
            &consumer,
            manifest_name(),
            "[package]\nname = \"consumer\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[dependencies]\ncrates_demo = \"0.0.0\"\n",
        );
        let _unused8 = write_crate_file(
            &consumer,
            "src/main.rs",
            "fn main() { println!(\"{}\", crates_demo::parser::parse() + crates_demo::lexer::lex()); }\n",
        );
        let _unused7 = write_crate_file(
            &consumer,
            ".cargo/config.toml",
            &format!(
                "[source.crates-io]\nreplace-with = \"vendored\"\n[source.vendored]\ndirectory = \"{}\"\n",
                house
                    .join("vendor")
                    .display()
                    .to_string()
                    .replace('\\', "/")
            ),
        );
        let output = Command::new(&cargo)
            .args(["run", "--offline", "--quiet"])
            .current_dir(&consumer)
            .env("PATH", &path)
            .env("RUSTC", &rustc)
            .env("RUSTDOC", &rustdoc)
            .env("RUSTFLAGS", format!("-L {}", std_dir.display()))
            .env("CARGO_TARGET_DIR", scratch.path().join("target"))
            .env("CARGO_HOME", scratch.path().join("cargo_home"))
            .output()
            .expect("cargo run");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "3");
    }

    #[cfg(unix)]
    #[test]
    fn api_check_fails_on_breaking_change_unless_major() {
        if env_test_in_child("crates::tests::api_check_fails_on_breaking_change_unless_major") {
            return;
        }
        let scratch = scratch_dir();
        let repo = scratch.path().join("repo");
        fs::create_dir_all(&repo).expect("repo dir");
        let _unused6 = write_crate_file(
            &repo,
            &format!("pkg/{}", manifest_name()),
            "[package]\nname = \"pkg\"\n",
        );
        let _unused5 = write_crate_file(&repo, "pkg/src/lib.rs", "pub fn hello() {}\n");
        for args in [
            &["init", "-q"][..],
            &["add", "."],
            &["commit", "-q", "-m", "x"],
            &["tag", "v1.2.0"],
        ] {
            let _unused4 = dx_test_scratch::git(&repo, &repo, args).unwrap();
        }
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let mapped = crates_package_paths(&files).expect("paths");
        let args_log = scratch.path().join("args");
        let exported = scratch.path().join("exported");
        let fake = scratch.path().join("cargo-semver-checks");
        dx_testing::executable_script(
            &fake,
            &format!(
                "#!/bin/sh\necho \"$@\" > {}\nwhile [ $# -gt 0 ]; do if [ \"$1\" = --baseline-root ]; then cp \"$2/{}\" {}; fi; shift; done\necho '--- failure pub_function_missing: pub fn removed or renamed ---'\nexit 1\n",
                args_log.display(),
                manifest_name(),
                exported.display()
            ),
        );
        let repo_dir = repo.display().to_string();
        let run_in = |dir: &str, version: &str, mode: ApiCheckMode| {
            with_env(&[("BUILD_WORKSPACE_DIRECTORY", Some(&repo_dir))], || {
                crates_api_report(
                    Some(&fake),
                    &[],
                    &mapped,
                    ("pkg", version),
                    (mode, Baseline::Git),
                    dir,
                )
            })
        };
        let run = |version: &str, mode: ApiCheckMode| run_in("pkg", version, mode);
        let refused = run("1.2.1", ApiCheckMode::Fail).expect_err("patch bump refused");
        assert!(matches!(refused, CratesError::ApiCheck(_)));
        assert!(refused.to_string().contains("1.2.0 -> 1.2.1"), "{refused}");
        let logged = fs::read_to_string(&args_log).expect("args");
        assert!(logged.contains("--baseline-root"), "{logged}");
        assert!(!logged.contains("--baseline-rev"), "{logged}");
        assert_eq!(
            fs::read_to_string(&exported).expect("exported manifest"),
            "[package]\nname = \"pkg\"\n"
        );
        run("2.0.0", ApiCheckMode::Fail).expect("expected success");
        run("1.2.1", ApiCheckMode::Warn).expect("expected success");
        fs::remove_file(&args_log).expect("clear log");
        run("1.2.1", ApiCheckMode::Off).expect("expected success");
        assert!(!args_log.exists(), "off must not run the tool");
        run_in("moved", "2.0.0", ApiCheckMode::Fail).expect("expected success");
        assert!(
            !args_log.exists(),
            "a crate missing at the tag skips the tool"
        );
    }

    #[test]
    fn api_check_with_the_pinned_semver_checks_binary() {
        let pinned = env::var("CARGO_SEMVER_CHECKS").unwrap_or_default();
        let cargo = env::var("DX_TEST_CARGO").unwrap_or_default();
        if pinned.is_empty() || cargo.is_empty() {
            drop(writeln!(
                io::stdout(),
                "skipped: run under Bazel for the pinned cargo-semver-checks and toolchain"
            ));
            return;
        }
        if env_test_in_child("crates::tests::api_check_with_the_pinned_semver_checks_binary") {
            return;
        }
        let tool = resolve_runfile(&pinned).expect("pinned tool");
        let cargo_checked = resolve_runfile(&cargo).expect("cargo");
        let rustc = resolve_runfile(&env::var("DX_TEST_RUSTC").expect("rustc")).expect("rustc");
        let rustdoc =
            resolve_runfile(&env::var("DX_TEST_RUSTDOC").expect("rustdoc")).expect("rustdoc");
        let mut dirs: Vec<PathBuf> = Vec::new();
        for bin in [&cargo_checked, &rustc, &rustdoc] {
            let dir = bin.parent().expect("tool dir").to_path_buf();
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        if let Some(old) = env::var_os("PATH") {
            dirs.extend(env::split_paths(&old));
        }
        let path = env::join_paths(dirs).expect("PATH");
        let path_owned = path.to_str().expect("PATH is UTF-8").to_owned();
        let scratch = scratch_dir();
        let repo = scratch.path().join("repo");
        let manifest = "[package]\nname = \"pkg\"\nversion = \"1.2.0\"\nedition = \"2021\"\n";
        let _unused3 = write_crate_file(&repo, &format!("pkg/{}", manifest_name()), manifest);
        let _unused2 = write_crate_file(&repo, "pkg/src/lib.rs", "pub fn hello() {}\n");
        for args in [
            &["init", "-q"][..],
            &["add", "."],
            &["commit", "-q", "-m", "x"],
            &["tag", "v1.2.0"],
        ] {
            let _unused1 = dx_test_scratch::git(&repo, &repo, args).unwrap();
        }
        let current = scratch.path().join("in/pkg");
        let files = vec![
            write_crate_file(&current, manifest_name(), manifest),
            write_crate_file(&current, "src/lib.rs", "\n"),
        ];
        let mapped = crates_package_paths(&files).expect("paths");
        let repo_dir = repo.display().to_string();
        let cargo_home = scratch.path().join("cargo-home").display().to_string();
        let cargo_owned = cargo_checked.display().to_string();
        let rustc_owned = rustc.display().to_string();
        let rustdoc_owned = rustdoc.display().to_string();
        let env = [
            ("BUILD_WORKSPACE_DIRECTORY", Some(repo_dir.as_str())),
            ("PATH", Some(path_owned.as_str())),
            ("CARGO", Some(cargo_owned.as_str())),
            ("RUSTC", Some(rustc_owned.as_str())),
            ("RUSTDOC", Some(rustdoc_owned.as_str())),
            ("CARGO_HOME", Some(cargo_home.as_str())),
            ("CARGO_NET_OFFLINE", Some("true")),
        ];
        let run = |version: &str| {
            with_env(&env, || {
                crates_api_report(
                    Some(&tool),
                    &[],
                    &mapped,
                    ("pkg", version),
                    (ApiCheckMode::Fail, Baseline::Git),
                    "pkg",
                )
            })
        };
        let refused = run("1.2.1").expect_err("patch bump refused");
        assert!(matches!(refused, CratesError::ApiCheck(_)));
        assert!(refused.to_string().contains("1.2.0 -> 1.2.1"), "{refused}");
        run("2.0.0").expect("expected success");
    }

    #[test]
    fn semver_changes_lists_failed_lints() {
        let out = "--- failure pub_fn_missing: pub fn removed ---\nnote\n  --- failure enum_variant_added: variant added ---\n";
        assert_eq!(
            semver_changes(out),
            vec![
                "pub_fn_missing: pub fn removed",
                "enum_variant_added: variant added"
            ]
        );
    }

    #[cfg(unix)]
    fn published_crate(members: &[(&str, &str)]) -> Vec<u8> {
        let mut tar = dx_archive::TarWriter::new();
        for rel_row in members {
            let (rel, body) = *rel_row;
            tar.add_file(&format!("crates_demo-0.0.0/{&rel}"), body.as_bytes(), 0o644)
                .expect("append");
        }
        tar.finish().expect("finish tar.gz")
    }

    #[cfg(unix)]
    fn crates_registry(body: Vec<u8>, index_version: &str, cksum: Option<&str>) -> String {
        let cksum_next = cksum.map_or_else(|| dx_digest::sha256_hex(&body), str::to_owned);
        static_registry(|_| {
            vec![
                (
                    format!("/index/{}", index_path("crates_demo")),
                    format!(
                        "{{\"name\":\"crates_demo\",\"vers\":\"{index_version}\",\"cksum\":\"{cksum_next}\"}}\n"
                    )
                    .into_bytes(),
                ),
                ("/dl/crates_demo/0.0.0/download".to_owned(), body),
            ]
        })
    }

    #[cfg(unix)]
    fn fetch_demo(registry: &str, files: &[PathBuf], dest: &Path) -> Result<PathBuf, CratesError> {
        fetch_published_crate(
            &format!("{registry}/index"),
            &format!("{registry}/dl"),
            "crates_demo",
            "0.0.0",
            files,
            dest,
        )
    }

    #[cfg(unix)]
    fn pinned_members(manifest: &str) -> Vec<(&str, &str)> {
        vec![
            (
                manifest_name(),
                "[package]\nname = \"crates_demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n# normalized\n",
            ),
            ("Cargo.toml.orig", manifest),
            (Ecosystem::Cargo.lockfile(), "version = 4\n"),
            (".cargo_vcs_info.json", "{}\n"),
            ("src/lib.rs", "pub mod parser;\npub mod lexer;\n"),
            ("src/parser/mod.rs", "pub fn parse() -> u8 { 1 }\n"),
        ]
    }

    #[cfg(unix)]
    #[test]
    fn fetch_published_crate_keeps_a_crate_of_pinned_sources() {
        let scratch = scratch_dir();
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let body = published_crate(&pinned_members(DEMO_MANIFEST));
        let registry = crates_registry(body.clone(), "0.0.0", None);
        let dest = scratch.path().join("out");
        let path = fetch_demo(&registry, &files, &dest).expect("fetched");
        assert_eq!(path, dest.join("crates_demo-0.0.0.crate"));
        assert_eq!(fs::read(&path).expect("crate"), body);
    }

    #[cfg(unix)]
    #[test]
    fn fetch_published_crate_refuses_a_checksum_mismatch() {
        let scratch = scratch_dir();
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let body = published_crate(&pinned_members(DEMO_MANIFEST));
        let registry = crates_registry(body, "0.0.0", Some(&"0".repeat(64)));
        let dest = scratch.path().join("out");
        let error = fetch_demo(&registry, &files, &dest).expect_err("mismatch");
        assert!(
            matches!(
                error,
                CratesError::ChecksumMismatch {
                    file_name: _,
                    expected: _,
                    got: _
                }
            ),
            "{error}"
        );
        assert!(!dest.join("crates_demo-0.0.0.crate").exists());
    }

    #[cfg(unix)]
    #[test]
    fn fetch_published_crate_refuses_a_version_missing_from_the_index() {
        let scratch = scratch_dir();
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let body = published_crate(&pinned_members(DEMO_MANIFEST));
        let registry = crates_registry(body, "0.0.1", None);
        let error =
            fetch_demo(&registry, &files, &scratch.path().join("out")).expect_err("missing");
        assert!(
            matches!(
                error,
                CratesError::NotPublished {
                    name: _,
                    version: _
                }
            ),
            "{error}"
        );
        assert!(error.to_string().contains("crates_demo 0.0.0"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn fetch_published_crate_refuses_an_extra_member() {
        let scratch = scratch_dir();
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let mut members = pinned_members(DEMO_MANIFEST);
        members.push(("build.rs", "fn main() {}\n"));
        let registry = crates_registry(published_crate(&members), "0.0.0", None);
        let error = fetch_demo(&registry, &files, &scratch.path().join("out")).expect_err("extra");
        let CratesError::ForeignMember {
            ref member,
            reason,
            file_name: _,
        } = error
        else {
            panic!("{error}");
        };
        assert_eq!(member, "crates_demo-0.0.0/build.rs");
        assert_eq!(reason, "is not a pinned source file");
    }

    #[cfg(unix)]
    #[test]
    fn fetch_published_crate_refuses_a_changed_manifest() {
        let scratch = scratch_dir();
        let files = nested_crate(&scratch.path().join("in/pkg"));
        let changed = format!("{DEMO_MANIFEST}build = \"build.rs\"\n");
        let registry = crates_registry(published_crate(&pinned_members(&changed)), "0.0.0", None);
        let error =
            fetch_demo(&registry, &files, &scratch.path().join("out")).expect_err("changed");
        let CratesError::ForeignMember {
            ref member,
            reason,
            file_name: _,
        } = error
        else {
            panic!("{error}");
        };
        assert_eq!(member, "crates_demo-0.0.0/Cargo.toml.orig");
        assert_eq!(reason, "differs from the pinned source file");
    }
}
