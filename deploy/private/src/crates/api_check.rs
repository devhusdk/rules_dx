use super::cargo::Cargo;
use super::error::CratesError;
use super::manifest_name;
use super::registry::published_below;
use crate::Env;
use crate::api_compat::{
    ApiCheckMode, Baseline, Outcome, changes_or_failure, conclude, export_git_dir,
    previous_git_tag, workspace_dir,
};
use crate::run::run_publish;
use crate::stage::{stage_mapped, tempfile_stage_dir};
use std::path::{Path, PathBuf};

pub(super) fn semver_changes(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("--- failure "))
        .map(|line| line.trim_end_matches(" ---").to_owned())
        .collect()
}

fn crates_api_check(
    cargo: &Cargo<'_>,
    mapped: &[(PathBuf, String)],
    version: &str,
    crate_name: &str,
    baseline: Baseline,
    crate_dir: &str,
) -> Result<Outcome, CratesError> {
    let mut export_dir = None;
    let (previous, baseline_args) = if baseline == Baseline::Git {
        let tag = match previous_git_tag(&workspace_dir(cargo.env), version) {
            Ok(Some(tag)) => tag,
            Ok(None) => return Ok(Outcome::FirstRelease),
            Err(error) => return Ok(Outcome::Skipped(error.to_string())),
        };
        let dest = tempfile_stage_dir("crates-api-base-").map_err(CratesError::TempDir)?;
        match export_git_dir(
            &workspace_dir(cargo.env),
            crate_dir,
            &tag,
            &dest,
            manifest_name(),
        ) {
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
            let mut cmd = cargo.command(&[]);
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

pub(super) fn crates_api_report(
    env: &Env,
    semver_checks: Option<&Path>,
    tool_env: &[(String, String)],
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
            &Cargo {
                env,
                program,
                toolchain: tool_env,
            },
            mapped,
            version,
            crate_name,
            baseline,
            crate_dir,
        )?,
        None => Outcome::Skipped("cargo-semver-checks is not available".to_owned()),
    };
    conclude("crates_deploy", mode, version, outcome).map_err(CratesError::ApiCheck)
}
