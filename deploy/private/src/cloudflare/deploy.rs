use super::error::PagesError;
use super::identity::{pages_identity_error, pages_intent};
use super::scan::pages_scan_site;
use super::wrangler::{
    pages_failure_text, pages_parse_output, pages_stage, pages_token_error, pages_wrangler_args,
};
use super::{PagesEnv, PagesFile, PagesLaunch};
use crate::run::{pages_redact, run_publish};
use dx_process_core::capture::RunError;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::process::Stdio;

pub(super) fn pages_fail(err: &mut dyn io::Write, name: &str, message: &str) -> i32 {
    dx_output::write_stderr(
        err,
        format_args!("cloudflare_pages_deploy: {name}: {message}\n"),
    );
    1
}

pub(super) fn pages_report(
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
    name: &str,
    lines: &[String],
) -> i32 {
    let mut text = lines.join("\n");
    text.push('\n');
    match out.write_all(text.as_bytes()) {
        Ok(()) => 0,
        Err(error) => pages_fail(err, name, &format!("cannot write the report: {error}")),
    }
}

pub(crate) fn pages_deploy_run(
    launch: &PagesLaunch<'_>,
    site: &Path,
    wrangler: &Path,
    env: &PagesEnv,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    pages_deploy_with(
        launch,
        site,
        wrangler,
        env,
        &crate::tempfile_stage_dir,
        out,
        err,
    )
}

fn pages_validate(
    launch: &PagesLaunch<'_>,
    site: &Path,
    account_id: Option<&str>,
) -> Result<(Vec<PagesFile>, &'static str), PagesError> {
    if let Some(message) = pages_identity_error(
        launch.account_id,
        launch.project,
        launch.branch,
        launch.production_branch,
    ) {
        return Err(PagesError::Identity(message));
    }
    if let Some(account) = account_id.filter(|value| !value.is_empty())
        && account != launch.account_id
    {
        return Err(PagesError::AccountMismatch);
    }
    let files = pages_scan_site(site)?;
    Ok((files, pages_intent(launch.branch, launch.production_branch)))
}

pub(super) fn pages_check_run(
    launch: &PagesLaunch<'_>,
    site: &Path,
    account_id: Option<&str>,
    build_mode: &str,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    let (files, intent) = match pages_validate(launch, site, account_id) {
        Ok(checked) => checked,
        Err(error) => return pages_fail(err, launch.deploy_name, &error.to_string()),
    };
    let bytes: u64 = files.iter().map(|file| file.size).sum();
    pages_report(
        out,
        err,
        launch.deploy_name,
        &[
            format!(
                "cloudflare_pages_deploy: checked {} (branch {}, {intent}, build_mode: {build_mode}); nothing uploaded",
                launch.project, launch.branch
            ),
            format!("  account: {}", launch.account_id),
            format!("  project: {}", launch.project),
            format!("  branch: {}", launch.branch),
            format!("  intent: {intent}"),
            format!("  files: {} ({bytes} bytes)", files.len()),
            "  publish: CLOUDFLARE_PUBLISH_APPROVED=1 with CLOUDFLARE_API_TOKEN, then dx deploy --apply"
                .to_owned(),
        ],
    )
}

pub(super) fn pages_deploy_with(
    launch: &PagesLaunch<'_>,
    site: &Path,
    wrangler: &Path,
    env: &PagesEnv,
    stage_dir: &dyn Fn(&str) -> io::Result<PathBuf>,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    let name = launch.deploy_name;
    if let Some(message) = pages_token_error(&env.token) {
        return pages_fail(err, name, message);
    }
    let (files, intent) = match pages_validate(launch, site, env.account_id.as_deref()) {
        Ok(checked) => checked,
        Err(error) => return pages_fail(err, name, &error.to_string()),
    };
    let work = match stage_dir("cloudflare-pages-") {
        Ok(dir) => dir,
        Err(error) => {
            return pages_fail(
                err,
                name,
                &format!("cannot create a work directory: {error}"),
            );
        }
    };
    let code = pages_deploy_staged(
        launch,
        &StagedPages {
            env,
            files: &files,
            intent,
            work: &work,
            wrangler,
        },
        out,
        err,
    );
    dx_atomic_fs::discard_dir(&work);
    code
}

pub(super) struct StagedPages<'input> {
    pub(super) env: &'input PagesEnv,
    pub(super) files: &'input [PagesFile],
    pub(super) intent: &'input str,
    pub(super) work: &'input Path,
    pub(super) wrangler: &'input Path,
}

pub(super) fn pages_deploy_staged(
    launch: &PagesLaunch<'_>,
    staged_pages: &StagedPages<'_>,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    let StagedPages {
        env,
        files,
        intent,
        work,
        wrangler,
    } = *staged_pages;
    let name = launch.deploy_name;
    let staged = work.join("site");
    let home = work.join("home");
    let result_file = work.join("wrangler-output.ndjson");
    let log_dir = work.join("logs");
    for dir in [&staged, &home, &log_dir] {
        if let Err(error) = fs::create_dir_all(dir) {
            return pages_fail(
                err,
                name,
                &format!("cannot create {}: {error}", dir.display()),
            );
        }
    }
    if let Err(error) = pages_stage(files, &staged) {
        return pages_fail(err, name, &error.to_string());
    }
    let mut command = Command::new(wrangler);
    let _unused1 = command
        .args(pages_wrangler_args(&staged, launch.project, launch.branch))
        .env_clear()
        .current_dir(work)
        .stdin(Stdio::null());
    for key_row in &env.passthrough {
        let (ref key, ref value) = *key_row;
        let _unused2 = command.env(key, value);
    }
    let _unused3 = command
        .env("CLOUDFLARE_API_TOKEN", &env.token)
        .env("CLOUDFLARE_ACCOUNT_ID", launch.account_id)
        .env("BAZEL_BINDIR", ".")
        .env("CI", "1")
        .env("WRANGLER_SEND_METRICS", "false")
        .env("WRANGLER_OUTPUT_FILE_PATH", &result_file)
        .env("WRANGLER_LOG_PATH", &log_dir)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"));
    let output = match run_publish(&mut command) {
        Ok(output) => output,
        Err(RunError::Spawn { source, .. }) => {
            return pages_fail(
                err,
                name,
                &format!("cannot run wrangler {}: {source}", wrangler.display()),
            );
        }
        Err(error) => return pages_fail(err, name, &error.to_string()),
    };
    if !output.success() {
        let (code, ending) = match output.code {
            Some(code) => (code, format!("failed with exit {code}")),
            None => (1i32, "was killed by a signal".to_owned()),
        };
        let tail = pages_failure_text(&output, &env.token);
        dx_output::write_stderr(
            err,
            format_args!(
                "cloudflare_pages_deploy: {name}: wrangler {ending}; nothing is confirmed published\n{tail}\n"
            ),
        );
        return code;
    }
    let text = fs::read_to_string(&result_file).unwrap_or_default();
    let deployment = match pages_parse_output(&text, launch.project, intent) {
        Ok(deployment) => deployment,
        Err(error) => return pages_fail(err, name, &pages_redact(&error.to_string(), &env.token)),
    };
    let bytes: u64 = files.iter().map(|file| file.size).sum();
    pages_report(
        out,
        err,
        name,
        &[
            format!(
                "cloudflare_pages_deploy: deployed {} (branch {}, {}, build_mode: {})",
                launch.project, launch.branch, deployment.environment, env.build_mode
            ),
            format!("  account: {}", launch.account_id),
            format!("  project: {}", launch.project),
            format!("  branch: {}", launch.branch),
            format!("  intent: {}", deployment.environment),
            format!("  files: {} ({bytes} bytes)", files.len()),
            format!("  deployment: {}", deployment.id),
            format!("  url: {}", deployment.url),
        ],
    )
}
