use super::error::{NpmApiCheck, NpmError};
use super::manifest_name;
use super::pack::npm_manifest_version;
use crate::Env;
use crate::api_compat::{
    Baseline, Outcome, failure_lines, fetch_to_with, fetch_with, highest_below, previous_git_tag,
    workspace_dir,
};
use crate::archive::archive_extract;
use crate::run::{PUBLISH_CHILD_ENV_KEEP, run_publish, runfiles_command};
use crate::stage::tempfile_stage_dir;
use std::fs;
use std::path::Path;

fn api_report_declarations(report: &str) -> Vec<&str> {
    report
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !["//", "```", "#", "("]
                    .iter()
                    .any(|prefix| line.starts_with(prefix))
        })
        .collect()
}

pub(super) fn api_breaking(published: &str, staged: &str) -> Vec<String> {
    let staged_next = api_report_declarations(staged);
    api_report_declarations(published)
        .into_iter()
        .filter(|line| !staged_next.contains(line))
        .map(str::to_owned)
        .collect()
}

fn package_version_and_types(package_dir: &Path) -> Result<(String, Option<String>), NpmError> {
    let body =
        fs::read_to_string(package_dir.join(manifest_name())).map_err(NpmError::ManifestRead)?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(NpmError::ManifestJson)?;
    let version = npm_manifest_version(&json);
    let types = json
        .get("types")
        .and_then(serde_json::Value::as_str)
        .or_else(|| json.get("typings").and_then(serde_json::Value::as_str))
        .map(|types| types.trim_start_matches("./").to_owned());
    Ok((version, types))
}

fn extract_api_report(
    env: &Env,
    api_extractor: &Path,
    work: &Path,
    package_dir: &Path,
    types: &str,
) -> Result<Result<String, Vec<String>>, NpmError> {
    let report_dir = work.join("report");
    fs::create_dir_all(&report_dir).map_err(NpmError::WriteConfig)?;
    let config = serde_json::json!({
        "projectFolder": package_dir,
        "mainEntryPointFilePath": package_dir.join(types),
        "compiler": {
            "overrideTsconfig": {
                "compilerOptions": {"skipLibCheck": true},
                "files": [types],
            },
        },
        "apiReport": {
            "enabled": true,
            "reportFolder": report_dir,
            "reportTempFolder": work.join("temp"),
        },
        "docModel": {"enabled": false},
        "dtsRollup": {"enabled": false},
        "tsdocMetadata": {"enabled": false},
    });
    let config_path = package_dir.join("dx-api-extractor.json");
    fs::write(&config_path, config.to_string()).map_err(NpmError::WriteConfig)?;
    let output = run_publish(
        runfiles_command(
            env,
            api_extractor,
            &[PUBLISH_CHILD_ENV_KEEP],
            &[("BAZEL_BINDIR", ".")],
        )
        .args(["run", "--local", "--config"])
        .arg(&config_path)
        .current_dir(package_dir),
    )
    .map_err(NpmError::ApiExtractorRun)?;
    if !output.success() {
        return Ok(Err(failure_lines(&format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))));
    }
    let report = fs::read_dir(&report_dir)
        .map_err(NpmError::ReportDir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.to_string_lossy().ends_with(".api.md"))
        .ok_or(NpmError::NoReport)?;
    fs::read_to_string(report)
        .map(Ok)
        .map_err(NpmError::ReadReport)
}

pub(super) fn npm_published(body: &str) -> Vec<(String, String)> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    json.get("versions")
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(version, meta)| {
            let tarball = meta.pointer("/dist/tarball")?.as_str()?;
            Some((version.clone(), tarball.to_owned()))
        })
        .collect()
}

pub(super) fn npm_api_check(
    env: &Env,
    client: &dx_http::Client,
    staged_tgz: &Path,
    name: &str,
    check: &NpmApiCheck<'_>,
) -> Result<(String, Outcome), NpmError> {
    let work = tempfile_stage_dir("npm-api-").map_err(NpmError::TempDir)?;
    let result = npm_api_diff(env, client, staged_tgz, name, check, &work);
    dx_atomic_fs::discard_dir(&work);
    result
}

fn npm_api_diff(
    env: &Env,
    client: &dx_http::Client,
    staged_tgz: &Path,
    name: &str,
    check: &NpmApiCheck<'_>,
    work: &Path,
) -> Result<(String, Outcome), NpmError> {
    let staged_dir = work.join("staged");
    drop(archive_extract(staged_tgz, &staged_dir).map_err(NpmError::Extract)?);
    let staged_pkg = staged_dir.join("package");
    let (version, types) = package_version_and_types(&staged_pkg)?;
    let skipped = |why: String| Ok((version.clone(), Outcome::Skipped(why)));
    let Some(types_next) = types else {
        return skipped("package has no types entry".to_owned());
    };
    let url = format!(
        "{}/{}",
        check.registry.trim_end_matches('/'),
        name.replace('/', "%2f")
    );
    let published = match fetch_with(client, &url, 256 << 20) {
        Ok(Some(body)) => npm_published(&String::from_utf8_lossy(&body)),
        Ok(None) => Vec::new(),
        Err(error) => return skipped(error.to_string()),
    };
    let previous = if check.baseline == Baseline::Git {
        match previous_git_tag(&workspace_dir(env), &version) {
            Ok(tag) => tag.map(|tag_owned| tag_owned.trim_start_matches('v').to_owned()),
            Err(error) => return skipped(error.to_string()),
        }
    } else {
        highest_below(published.iter().map(|pair| pair.0.as_str()), &version)
    };
    let Some(previous_next) = previous else {
        return Ok((version, Outcome::FirstRelease));
    };
    let Some(entry) = published.iter().find(|pair| pair.0 == previous_next) else {
        return skipped(format!(
            "{name} {previous_next} is not on {}",
            check.registry
        ));
    };
    let tarball = &entry.1;
    let published_tgz = work.join("published.tgz");
    let published_dir = work.join("published");
    match fetch_to_with(client, tarball, &published_tgz, 512 << 20) {
        Ok(true) => {}
        Ok(false) => return skipped(format!("{tarball} not found")),
        Err(error) => return skipped(error.to_string()),
    }
    drop(archive_extract(&published_tgz, &published_dir).map_err(NpmError::Extract)?);
    let published_pkg = published_dir.join("package");
    let (_, published_types) = package_version_and_types(&published_pkg)?;
    let Some(published_types_next) = published_types else {
        return skipped(format!("published {previous_next} has no types entry"));
    };
    let staged_report = extract_api_report(
        env,
        check.api_extractor,
        &staged_dir,
        &staged_pkg,
        &types_next,
    )?;
    let published_report = extract_api_report(
        env,
        check.api_extractor,
        &published_dir,
        &published_pkg,
        &published_types_next,
    )?;
    let outcome = match (published_report, staged_report) {
        (Ok(published_text), Ok(staged_text)) => Outcome::Compared {
            previous: previous_next,
            changes: api_breaking(&published_text, &staged_text),
        },
        (Err(lines), _) | (_, Err(lines)) => Outcome::ToolFailed {
            previous: previous_next,
            tool: "api-extractor",
            lines,
        },
    };
    Ok((version, outcome))
}
