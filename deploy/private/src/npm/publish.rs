use crate::Env;
use crate::config::stderr_line;
use crate::run::{
    OwnerGate, PUBLISH_CHILD_ENV_KEEP, exit_text, print_redacted, run_publish, scrubbed_command,
};
use crate::stage::{plain_token_refusal, tempfile_stage_dir, write_secure_file};
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::path::PathBuf;

const NPM_CHILD_ENV_EXTRA: &[&str] = &[
    "CI",
    "NODE_EXTRA_CA_CERTS",
    "NODE_OPTIONS",
    "ComSpec",
    "GITHUB_ACTIONS",
    "GITHUB_WORKFLOW_REF",
    "GITHUB_REPOSITORY",
    "GITHUB_REPOSITORY_ID",
    "GITHUB_REPOSITORY_OWNER_ID",
    "GITHUB_SERVER_URL",
    "GITHUB_EVENT_NAME",
    "GITHUB_REF",
    "GITHUB_SHA",
    "GITHUB_RUN_ID",
    "GITHUB_RUN_ATTEMPT",
    "RUNNER_ENVIRONMENT",
    "ACTIONS_ID_TOKEN_REQUEST_URL",
    "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    "GITLAB_CI",
    "SIGSTORE_ID_TOKEN",
    "CI_",
    "GITLAB_",
];

pub(crate) const NPM_GATE: OwnerGate = OwnerGate {
    tool: "npm_deploy",
    action: "publish",
    credentials: &["NPM_API_TOKEN"],
    approved: "NPM_PUBLISH_APPROVED",
};

pub(crate) fn npm_npmrc_line(host: &str, token: &str) -> String {
    format!("//{host}/:_authToken={token}\n")
}

pub(crate) fn npm_write_npmrc(host: &str, token: &str) -> io::Result<PathBuf> {
    let dir = tempfile_stage_dir("npm-publish-")?;
    match write_secure_file(&dir, ".npmrc", &npm_npmrc_line(host, token)) {
        Ok(path) => Ok(path),
        Err(error) => {
            dx_atomic_fs::discard_dir(&dir);
            Err(error)
        }
    }
}

pub(crate) fn npm_run_publish(
    env: &Env,
    node: &Path,
    npm_cli: &Path,
    host: &str,
    token: &str,
    args: &[OsString],
) -> i32 {
    if let Some(refusal) = plain_token_refusal("npm_deploy", token, &[]) {
        stderr_line(format_args!("{refusal}"));
        return 1;
    }
    let npmrc = match npm_write_npmrc(host, token) {
        Ok(path) => path,
        Err(error) => {
            stderr_line(format_args!("npm_deploy: {error}"));
            return 1;
        }
    };
    let output = run_publish(
        scrubbed_command(
            env,
            node,
            &[PUBLISH_CHILD_ENV_KEEP, NPM_CHILD_ENV_EXTRA],
            &[],
        )
        .arg("--use-system-ca")
        .arg(npm_cli)
        .args(args)
        .arg("--userconfig")
        .arg(&npmrc),
    );
    if let Some(dir) = npmrc.parent() {
        dx_atomic_fs::discard_dir(dir);
    }
    match output {
        Ok(out) => {
            print_redacted(&out, token);
            if out.success() {
                0i32
            } else {
                stderr_line(format_args!(
                    "npm_deploy: npm publish failed with {}",
                    exit_text(&out)
                ));
                out.code.unwrap_or(1)
            }
        }
        Err(error) => {
            stderr_line(format_args!("npm_deploy: {error}"));
            1i32
        }
    }
}
