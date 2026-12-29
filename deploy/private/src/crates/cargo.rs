use super::error::CratesError;
use super::manifest::manifest_version;
use super::manifest_name;
use super::vendor::crates_package_paths;
use crate::Env;
use crate::run;
use crate::run::{DeployRun, PUBLISH_CHILD_ENV_KEEP, exit_text, run_publish, scrubbed_command};
use crate::stage::{PackageFile, stage_mapped, tempfile_stage_dir};
use dx_atomic_fs::path_io;
use dx_path_resolve::lookup;
use std::path::{Path, PathBuf};
use std::process::Command;

const CARGO_CHILD_ENV_EXTRA: &[&str] = &["CARGO_HOME", "RUSTUP_HOME"];

const CARGO_FAILURE_LINES: usize = 40;

pub(super) struct Cargo<'a> {
    pub(super) env: &'a Env,
    pub(super) program: &'a Path,
    pub(super) toolchain: &'a [(String, String)],
}

impl Cargo<'_> {
    pub(super) fn command(&self, extra: &[(&str, &str)]) -> Command {
        let mut pairs: Vec<(&str, &str)> = self
            .toolchain
            .iter()
            .map(|key_row| {
                let (ref key, ref value) = *key_row;
                (key.as_str(), value.as_str())
            })
            .collect();
        pairs.extend_from_slice(extra);
        scrubbed_command(
            self.env,
            self.program,
            &[PUBLISH_CHILD_ENV_KEEP, CARGO_CHILD_ENV_EXTRA],
            &pairs,
        )
    }
}

pub(super) fn cargo_toolchain_env(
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
    let path = lookup::join_around(dirs, run.env().var_os("PATH").unwrap_or_default(), []).ok()?;
    let text = |item: &Path| item.to_string_lossy().into_owned();
    let sysroot = format!("--sysroot={}", text(rustc.parent()?.parent()?));
    let tool_env = vec![
        ("CARGO".to_owned(), text(&cargo)),
        ("RUSTC".to_owned(), text(&rustc)),
        ("RUSTDOC".to_owned(), text(&rustdoc)),
        ("RUSTFLAGS".to_owned(), sysroot.clone()),
        ("RUSTDOCFLAGS".to_owned(), sysroot),
        ("PATH".to_owned(), path.to_string_lossy().into_owned()),
    ];
    Some((cargo, tool_env))
}

pub(super) fn crates_publish_staged(
    cargo: &Cargo<'_>,
    files: &[PackageFile],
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
    let text = path_io::read_to_string(&manifest).map_err(CratesError::Io)?;
    let _unused15 = manifest_version(&text, crate_name, version)?;
    cargo_publish(cargo, &manifest, token)
}

pub(super) fn cargo_publish(
    cargo: &Cargo<'_>,
    manifest: &Path,
    token: &str,
) -> Result<(), CratesError> {
    let mut cmd = cargo.command(&[("CARGO_REGISTRY_TOKEN", token)]);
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

pub(super) fn cargo_failure_lines(stderr: &[u8], token: &str) -> Vec<String> {
    let text = String::from_utf8_lossy(stderr);
    let text_next = if token.is_empty() {
        text.into_owned()
    } else {
        text.replace(token, "[redacted]")
    };
    run::tail_lines(text_next.lines(), CARGO_FAILURE_LINES)
}

pub(super) fn crates_package_check(
    cargo: &Cargo<'_>,
    mapped: &[(PathBuf, String)],
) -> Result<(), CratesError> {
    let staging = tempfile_stage_dir("crates-check-").map_err(CratesError::TempDir)?;
    let checked = stage_mapped(mapped, &staging)
        .map_err(CratesError::Stage)
        .and_then(|()| cargo_package_list(cargo, &staging.join(manifest_name())));
    dx_atomic_fs::discard_dir(&staging);
    checked
}

fn cargo_package_list(cargo: &Cargo<'_>, manifest: &Path) -> Result<(), CratesError> {
    let mut cmd = cargo.command(&[]);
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
