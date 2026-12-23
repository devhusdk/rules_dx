use super::with_header;
use crate::Ownership;
use dx_process_core::capture::{self, outside_repository};
use std::path::Path;
use std::sync::OnceLock;

pub(crate) const CONSUMER_WORKFLOW_OWNER: &str = "devhusdk";

pub(crate) const CONSUMER_WORKFLOW_REPO: &str = "rules_dx";

pub(crate) const CONSUMER_WORKFLOW_PATH: &str = ".github/workflows/reusable-consumer.yml";

pub const CONSUMER_WORKFLOW_PIN: &str = "48d2f34fc3783e9ce7c521cf5a83a4124d013bda";

pub(crate) const RELEASE_WORKFLOW_PATH: &str = ".github/workflows/reusable-release.yml";

pub(crate) const GITLAB_CI_PATH: &str = ".gitlab-ci.yml";

const GITLAB_TEMPLATE_URL: &str = "https://raw.githubusercontent.com/devhusdk/rules_dx/";

const GITLAB_TEMPLATE_PATH: &str = "/ci/gitlab/dx.gitlab-ci.yml";

pub(crate) const DEFAULT_BRANCH_FALLBACK: &str = "main";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CiProvider {
    Github,
    Gitlab,
    None,
}

impl CiProvider {
    #[must_use]
    #[inline]
    pub fn detect(root: &Path) -> Self {
        if root.join(GITLAB_CI_PATH).exists() {
            return Self::Gitlab;
        }
        if root.join(".github/workflows/ci.yml").exists() {
            return Self::Github;
        }
        let gitlab_remote = !outside_repository(root)
            && git_line(root, &["remote", "get-url", "origin"])
                .is_some_and(|url| remote_is_gitlab(&url));
        if gitlab_remote {
            Self::Gitlab
        } else {
            Self::Github
        }
    }
}

pub(super) fn remote_is_gitlab(url: &str) -> bool {
    let (after_scheme, scp) = match url.split_once("://") {
        Some((_, rest)) => (rest, false),
        None => (url, true),
    };
    let authority = if scp {
        match after_scheme.split_once(':') {
            Some((authority, _)) if !authority.contains('/') => authority,
            _ => return false,
        }
    } else {
        after_scheme.split('/').next().unwrap_or_default()
    };
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = host_port.split(':').next().unwrap_or_default();
    host.to_ascii_lowercase().contains("gitlab")
}

fn git_line(root: &Path, args: &[&str]) -> Option<String> {
    let out = capture::run_checked(capture::git(root).args(args), capture::DEFAULT_TIMEOUT).ok()?;
    Some(out.stdout_text().trim().to_owned())
}

fn origin_branch(root: &Path) -> Option<String> {
    let head = git_line(
        root,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )?;
    let name = head.strip_prefix("origin/")?;
    let remote_ref = format!("refs/remotes/origin/{name}");
    let _commit = git_line(root, &["rev-parse", "--verify", "--quiet", &remote_ref])?;
    Some(name.to_owned())
}

#[must_use]
#[inline]
pub(crate) fn detect_default_branch(root: &Path) -> String {
    let configured = || git_line(root, &["config", "init.defaultBranch"]);
    if outside_repository(root) {
        // Why: outside a repository only the user's own Git config answers, and one process sees one.
        static OWN: OnceLock<Option<String>> = OnceLock::new();
        return pick_default_branch(None, || OWN.get_or_init(configured).clone());
    }
    pick_default_branch(origin_branch(root), configured)
}

pub(super) fn pick_default_branch(
    origin: Option<String>,
    configured: impl FnOnce() -> Option<String>,
) -> String {
    let plain = |name: &String| is_plain_branch(name);
    origin
        .filter(plain)
        .or_else(|| configured().filter(plain))
        .unwrap_or_else(|| DEFAULT_BRANCH_FALLBACK.to_owned())
}

fn is_plain_branch(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '/'))
}

#[must_use]
#[inline]
pub fn render_consumer_caller() -> String {
    render_consumer_caller_for(DEFAULT_BRANCH_FALLBACK)
}

#[must_use]
#[inline]
pub(crate) fn render_consumer_caller_for(branch: &str) -> String {
    let body = format!(
        "name: ci\non:\n  pull_request: {{}}\n  merge_group:\n    types: [checks_requested]\n  push:\n    branches: [{branch}]\n  workflow_dispatch: {{}}\njobs:\n  dx:\n    uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{CONSUMER_WORKFLOW_PATH}@{CONSUMER_WORKFLOW_PIN}\n    with:\n      remote_cache: ${{{{ vars.DX_REMOTE_CACHE }}}}\n      deploy_dry_run: true\n    secrets:\n      BUILDBUDDY_API_KEY: ${{{{ secrets.BUILDBUDDY_API_KEY }}}}\n      REMOTE_CACHE_HEADER: ${{{{ secrets.REMOTE_CACHE_HEADER }}}}\n    permissions:\n      actions: read\n      contents: write\n      pull-requests: write\n",
    );
    with_header(Ownership::Pin, ".github/workflows/ci.yml", &body)
}

#[must_use]
#[inline]
pub fn render_gitlab_caller() -> String {
    let body = format!(
        "include:\n  - remote: {GITLAB_TEMPLATE_URL}{CONSUMER_WORKFLOW_PIN}{GITLAB_TEMPLATE_PATH}\n"
    );
    with_header(Ownership::Pin, GITLAB_CI_PATH, &body)
}

#[must_use]
#[inline]
pub(crate) fn render_release_caller() -> String {
    let body = format!(
        "name: release\non:\n  push:\n    tags: ['v*']\n  workflow_dispatch:\n    inputs:\n      deployables:\n        description: 'JSON array of deployment labels to publish, in order. Empty publishes every deployment tagged release.'\n        required: false\n        default: ''\n      publish:\n        description: 'Publish after the dry run. A dispatch from a branch only plans and dry-runs; publishing needs a tag.'\n        type: boolean\n        default: false\njobs:\n  release:\n    uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{RELEASE_WORKFLOW_PATH}@{CONSUMER_WORKFLOW_PIN}\n    with:\n      deployables: ${{{{ inputs.deployables }}}}\n      publish: ${{{{ github.event_name != 'workflow_dispatch' || inputs.publish }}}}\n    secrets: inherit\n    permissions:\n      contents: write\n      id-token: write\n      attestations: write\n      packages: write\n",
    );
    with_header(Ownership::Pin, ".github/workflows/release.yml", &body)
}

pub(super) fn repin_gitlab_line(line: &str, pin: &str) -> String {
    let Some(start) = line.find(GITLAB_TEMPLATE_URL) else {
        return line.to_owned();
    };
    let from = start.saturating_add(GITLAB_TEMPLATE_URL.len());
    let Some((head, tail)) = line.split_at_checked(from) else {
        return line.to_owned();
    };
    tail.find(GITLAB_TEMPLATE_PATH)
        .and_then(|len| tail.get(len..))
        .map_or_else(|| line.to_owned(), |rest| format!("{head}{pin}{rest}"))
}
