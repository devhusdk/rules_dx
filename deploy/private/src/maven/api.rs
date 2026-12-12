use super::coordinates::maven_group_path;
use super::error::MavenError;
use crate::Env;
use crate::api_compat::{
    Baseline, Outcome, changes_or_failure, fetch, fetch_to, previous_git_tag, previous_release,
    workspace_dir,
};
use crate::run::{PUBLISH_CHILD_ENV_KEEP, run_publish, scrubbed_command};
use crate::tempfile_stage_dir;
use std::path::Path;

pub(super) fn japicmp_changes(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("---!") || line.starts_with("***!"))
        .filter(|line| !line.contains("MODIFIED CLASS") && !line.contains("MODIFIED INTERFACE"))
        .map(str::to_owned)
        .collect()
}

pub(super) fn maven_api_check(
    env: &Env,
    (java, japicmp): (&Path, &Path),
    baseline: Baseline,
    (group, artifact, version): (&str, &str, &str),
    jar: &Path,
    base_url: &str,
) -> Result<Outcome, MavenError> {
    let dir = format!(
        "{}/{}/{}",
        base_url.trim_end_matches('/'),
        maven_group_path(group),
        artifact
    );
    let previous = if baseline == Baseline::Git {
        match previous_git_tag(&workspace_dir(env), version) {
            Ok(tag) => tag.map(|tag_owned| tag_owned.trim_start_matches('v').to_owned()),
            Err(error) => return Ok(Outcome::Skipped(error.to_string())),
        }
    } else {
        match fetch(&format!("{dir}/maven-metadata.xml"), 1 << 20) {
            Ok(Some(body)) => previous_release(&String::from_utf8_lossy(&body), version),
            Ok(None) => None,
            Err(error) => return Ok(Outcome::Skipped(error.to_string())),
        }
    };
    let Some(previous_next) = previous else {
        return Ok(Outcome::FirstRelease);
    };
    let url = format!("{dir}/{previous_next}/{artifact}-{previous_next}.jar");
    let staging = tempfile_stage_dir("maven-api-").map_err(MavenError::TempDir)?;
    let baseline_jar = staging.join("baseline.jar");
    let outcome = match fetch_to(&url, &baseline_jar, 512 << 20) {
        Ok(true) => maven_api_compare(env, (java, japicmp), &previous_next, jar, &baseline_jar),
        Ok(false) => Ok(Outcome::Skipped(format!("{url} not found"))),
        Err(error) => Ok(Outcome::Skipped(error.to_string())),
    };
    dx_atomic_fs::discard_dir(&staging);
    outcome
}

pub(super) fn maven_api_compare(
    env: &Env,
    (java, japicmp): (&Path, &Path),
    previous: &str,
    jar: &Path,
    baseline_jar: &Path,
) -> Result<Outcome, MavenError> {
    let mut cmd = scrubbed_command(env, java, &[PUBLISH_CHILD_ENV_KEEP], &[]);
    let _unused1 = cmd
        .arg("-jar")
        .arg(japicmp)
        .arg("--old")
        .arg(baseline_jar)
        .arg("--new")
        .arg(jar)
        .args([
            "--only-incompatible",
            "--error-on-binary-incompatibility",
            "--error-on-source-incompatibility",
            "--ignore-missing-classes",
        ]);
    let output = run_publish(&mut cmd).map_err(MavenError::Japicmp)?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let changes = if output.success() {
        Vec::new()
    } else {
        changes_or_failure(japicmp_changes(&text), false, "japicmp", &text)
    };
    Ok(Outcome::Compared {
        previous: previous.to_owned(),
        changes,
    })
}
