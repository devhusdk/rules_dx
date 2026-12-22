use super::error::PypiError;
use crate::Env;
use crate::api_compat::{
    Baseline, Outcome, changes_or_failure, fetch, fetch_to, highest_below, previous_git_tag,
};
use crate::archive::archive_extract;
use crate::run::{PUBLISH_CHILD_ENV_KEEP, run_publish, scrubbed_command};
use crate::stage::tempfile_stage_dir;
use std::fs;
use std::path::Path;

#[derive(Debug)]
#[non_exhaustive]
pub struct PypiApiCheck<'prefix> {
    pub attestations_rloc: &'prefix str,
    pub baseline: &'prefix str,
    pub griffe_rloc: &'prefix str,
    pub mode: &'prefix str,
    pub package: &'prefix str,
    pub src: &'prefix str,
}

pub(super) fn griffe_changes(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| {
            line.split_once(".py:")
                .is_some_and(|(_, rest)| rest.starts_with(|ch: char| ch.is_ascii_digit()))
        })
        .map(str::to_owned)
        .collect()
}

pub(super) fn griffe_outcome(previous: String, success: bool, output: &str) -> Outcome {
    if success {
        return Outcome::Compared {
            previous,
            changes: Vec::new(),
        };
    }
    let changes = griffe_changes(output);
    let unchecked: Vec<String> = output
        .lines()
        .filter(|line| line.starts_with("could not check "))
        .map(str::to_owned)
        .collect();
    if unchecked.is_empty() {
        return Outcome::Compared {
            previous,
            changes: changes_or_failure(changes, success, "griffe", output),
        };
    }
    Outcome::Incomplete {
        previous,
        changes,
        unchecked,
    }
}

pub(super) fn pypi_previous_wheel(body: &str, next: &str) -> Option<(String, Option<String>)> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let releases = json.get("releases")?.as_object()?;
    let previous = highest_below(releases.keys().map(String::as_str), next)?;
    let wheel = releases[&previous]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|file| file["packagetype"] == "bdist_wheel" && file["yanked"] != true)
        .find_map(|file| file["url"].as_str().map(str::to_owned));
    Some((previous, wheel))
}

fn pypi_registry_baseline(
    project: &str,
    version: &str,
    wheel: &Path,
    work: &Path,
) -> Result<(String, Vec<String>), Outcome> {
    let url = format!("https://pypi.org/pypi/{project}/json");
    let body = match fetch(&url, 64 << 20) {
        Ok(Some(body)) => body,
        Ok(None) => return Err(Outcome::FirstRelease),
        Err(error) => return Err(Outcome::Skipped(error.to_string())),
    };
    let Some((previous, wheel_url)) = pypi_previous_wheel(&String::from_utf8_lossy(&body), version)
    else {
        return Err(Outcome::FirstRelease);
    };
    let Some(wheel_url_next) = wheel_url else {
        return Err(Outcome::Skipped(format!(
            "{project} {previous} has no wheel"
        )));
    };
    match fetch_to(&wheel_url_next, &work.join("old.zip"), 512 << 20) {
        Ok(true) => {}
        Ok(false) => return Err(Outcome::Skipped(format!("{wheel_url_next} not found"))),
        Err(error) => return Err(Outcome::Skipped(error.to_string())),
    }
    let extracted = fs::copy(wheel, work.join("new.zip"))
        .map(drop)
        .and_then(|()| archive_extract(&work.join("old.zip"), &work.join("old")).map(drop))
        .and_then(|()| archive_extract(&work.join("new.zip"), &work.join("new")).map(drop));
    if let Err(error) = extracted {
        return Err(Outcome::Skipped(format!(
            "cannot extract the wheels: {error}"
        )));
    }
    let args = vec![
        "--old-search".to_owned(),
        work.join("old").display().to_string(),
        "--search".to_owned(),
        work.join("new").display().to_string(),
    ];
    Ok((previous, args))
}

pub(super) fn pypi_api_check(
    env: &Env,
    griffe: &Path,
    (project, version): (&str, &str),
    wheel: &Path,
    check: &PypiApiCheck<'_>,
    workspace: &Path,
) -> Result<Outcome, PypiError> {
    let baseline = Baseline::parse(check.baseline)
        .ok_or_else(|| PypiError::InvalidBaseline(check.baseline.to_owned()))?;
    let work = tempfile_stage_dir("pypi-api-").map_err(PypiError::TempDir)?;
    let found = if baseline == Baseline::Git {
        match previous_git_tag(workspace, version) {
            Ok(Some(tag)) => Ok((
                tag.trim_start_matches('v').to_owned(),
                vec![
                    "--against".to_owned(),
                    tag,
                    "--search".to_owned(),
                    check.src.to_owned(),
                ],
            )),
            Ok(None) => Err(Outcome::FirstRelease),
            Err(error) => Err(Outcome::Skipped(error.to_string())),
        }
    } else {
        pypi_registry_baseline(project, version, wheel, &work)
    };
    let outcome = match found {
        Ok((previous, args)) => {
            let mut cmd = scrubbed_command(env, griffe, &[PUBLISH_CHILD_ENV_KEEP], &[]);
            let _unused3 = cmd
                .args(["check", check.package])
                .args(&args)
                .current_dir(workspace);
            run_publish(&mut cmd)
                .map_err(PypiError::Griffe)
                .map(|output| {
                    let text = format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    );
                    griffe_outcome(previous, output.success(), &text)
                })
        }
        Err(outcome) => Ok(outcome),
    };
    dx_atomic_fs::discard_dir(&work);
    outcome
}
