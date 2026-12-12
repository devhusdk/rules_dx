use super::error::PagesError;
use super::identity::pages_name_ok;
use super::{PagesDeployment, PagesFile};
use crate::run::pages_redact;
use crate::stage::copy_verified;
use dx_process_core::capture;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

const TAIL_LINES: usize = 20;

pub(crate) fn pages_wrangler_args(staged: &Path, project: &str, branch: &str) -> Vec<OsString> {
    vec![
        "pages".into(),
        "deploy".into(),
        staged.into(),
        "--project-name".into(),
        project.into(),
        "--branch".into(),
        branch.into(),
        "--commit-dirty=true".into(),
    ]
}

pub(crate) fn pages_parse_output(
    text: &str,
    project: &str,
    expected_environment: &str,
) -> Result<PagesDeployment, PagesError> {
    let mut found = None;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(PagesError::MalformedOutput)?;
        if value.get("type").and_then(serde_json::Value::as_str) == Some("pages-deploy-detailed") {
            found = Some(value);
        }
    }
    let Some(value) = found else {
        return Err(PagesError::NoRecord);
    };
    let text_field = |key: &str| value.get(key).and_then(serde_json::Value::as_str);
    let id = text_field("deployment_id").unwrap_or_default();
    let id_ok = pages_name_ok(id, 64, |ch| ch.is_ascii_alphanumeric() || ch == '-');
    if !id_ok {
        return Err(PagesError::BadId);
    }
    let url = text_field("url").unwrap_or_default();
    let url_ok = url.starts_with("https://")
        && url.len() > "https://".len()
        && url.chars().all(|ch| ch.is_ascii_graphic());
    if !url_ok {
        return Err(PagesError::BadUrl);
    }
    if let Some(reported) = text_field("pages_project")
        && reported != project
    {
        return Err(PagesError::WrongProject {
            reported: reported.to_owned(),
            project: project.to_owned(),
        });
    }
    let environment = match text_field("environment") {
        Some(reported) if reported == expected_environment => reported.to_owned(),
        Some(reported) => {
            return Err(PagesError::WrongEnvironment {
                id: id.to_owned(),
                reported: reported.to_owned(),
                expected: expected_environment.to_owned(),
            });
        }
        None => expected_environment.to_owned(),
    };
    Ok(PagesDeployment {
        id: id.to_owned(),
        url: url.to_owned(),
        environment,
    })
}

pub(super) fn pages_token_error(token: &str) -> Option<&'static str> {
    if token.is_empty() {
        return Some("CLOUDFLARE_API_TOKEN is not set; publishing nothing");
    }
    if token.len() > 512
        || token
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Some("CLOUDFLARE_API_TOKEN is malformed; publishing nothing");
    }
    None
}

pub(super) fn pages_stage(files: &[PagesFile], staged: &Path) -> Result<(), PagesError> {
    for file in files {
        let failed = |source| PagesError::Stage {
            rel: file.path.clone(),
            source,
        };
        let dest = staged.join(&file.path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(failed)?;
        }
        drop(copy_verified(&file.source, &dest).map_err(failed)?);
    }
    Ok(())
}

pub(super) fn pages_failure_text(output: &capture::Captured, token: &str) -> String {
    let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    let redacted = pages_redact(&text, token);
    let lines: Vec<&str> = redacted
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let start = lines.len().saturating_sub(TAIL_LINES);
    let mut tail = lines
        .iter()
        .skip(start)
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let lower = redacted.to_lowercase();
    if lower.contains("authentication error")
        || lower.contains("invalid access token")
        || lower.contains("unauthorized")
        || lower.contains("code: 10000")
    {
        tail.push_str(
            "\nauthentication failed: check that CLOUDFLARE_API_TOKEN is valid and can edit Cloudflare Pages for this account",
        );
    }
    tail
}
