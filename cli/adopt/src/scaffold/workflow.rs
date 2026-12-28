use super::plan::RELEASE_CALLER;
use super::with_header;
use crate::Ownership;
use dx_generate::GITLAB_CI;
use dx_module_bazel::RULES_DX;
use dx_process_core::capture::{self, DEFAULT_BRANCH_CANDIDATES, outside_repository};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::OnceLock;

pub(crate) const CONSUMER_WORKFLOW_OWNER: &str = "devhusdk";

pub(crate) const CONSUMER_WORKFLOW_REPO: &str = "rules_dx";

pub(crate) const CONSUMER_WORKFLOW_PATH: &str = ".github/workflows/reusable-consumer.yml";

pub const CONSUMER_WORKFLOW_PIN: &str = "4da106e0d3a6662f51ee2fc39c28c74fe45861f0";

pub(crate) const RELEASE_WORKFLOW_PATH: &str = ".github/workflows/reusable-release.yml";

pub(crate) const CONSUMER_CALLER: &str = ".github/workflows/ci.yml";

pub(crate) fn existing_caller(root: &Path) -> io::Result<Option<String>> {
    let Some((folder, name)) = CONSUMER_CALLER.rsplit_once('/') else {
        return Ok(None);
    };
    let entries = match fs::read_dir(root.join(folder)) {
        Ok(entries) => entries,
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let mut found = None;
    for entry in entries {
        let listed = entry?.file_name();
        let Some(listed) = listed.to_str() else {
            continue;
        };
        if listed == name {
            return Ok(Some(CONSUMER_CALLER.to_owned()));
        }
        if listed.eq_ignore_ascii_case(name) {
            found = Some(format!("{folder}/{listed}"));
        }
    }
    Ok(found)
}

const RELEASE_SECRETS: [&str; 25] = [
    "CLOUDFLARE_API_TOKEN",
    "CONAN_LOGIN_USERNAME",
    "CONAN_PASSWORD",
    "CPAN_API_TOKEN",
    "CPAN_API_USER",
    "CRATES_API_TOKEN",
    "HACKAGE_API_TOKEN",
    "HELM_API_TOKEN",
    "HELM_API_USER",
    "HEX_API_TOKEN",
    "HOMEBREW_TAP_API_TOKEN",
    "LUAROCKS_API_TOKEN",
    "MAVEN_PASSWORD",
    "MAVEN_USERNAME",
    "NPM_API_TOKEN",
    "NUGET_API_TOKEN",
    "OCI_API_TOKEN",
    "OCI_API_USER",
    "OCTOPUS_API_TOKEN",
    "OPAM_API_TOKEN",
    "PACKAGIST_API_TOKEN",
    "PACKAGIST_USERNAME",
    "PUB_API_TOKEN",
    "PYPI_API_TOKEN",
    "RUBYGEMS_API_TOKEN",
];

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
        if root.join(GITLAB_CI).exists() {
            return Self::Gitlab;
        }
        if existing_caller(root).is_ok_and(|found| found.is_some()) {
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

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DefaultBranch {
    pub(crate) name: String,
    pub(crate) guessed: bool,
}

fn existing_candidate(root: &Path) -> Option<String> {
    DEFAULT_BRANCH_CANDIDATES.iter().find_map(|candidate| {
        let commit = format!("{candidate}^{{commit}}");
        let _found = git_line(root, &["rev-parse", "--verify", "--quiet", &commit])?;
        Some(candidate.trim_start_matches("origin/").to_owned())
    })
}

#[must_use]
#[inline]
pub(crate) fn detect_default_branch(root: &Path) -> DefaultBranch {
    let configured = || git_line(root, &["config", "init.defaultBranch"]);
    if outside_repository(root) {
        // Why: outside a repository only the user's own Git config answers, and one process sees one.
        static OWN: OnceLock<Option<String>> = OnceLock::new();
        let branch = pick_default_branch(None, || None, || OWN.get_or_init(configured).clone());
        return DefaultBranch {
            guessed: false,
            ..branch
        };
    }
    let known = origin_branch(root).or_else(|| existing_candidate(root));
    let current = || git_line(root, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
    pick_default_branch(known, current, configured)
}

#[must_use]
#[inline]
pub fn guessed_branch(root: &Path) -> Option<String> {
    let branch = detect_default_branch(root);
    branch.guessed.then_some(branch.name)
}

pub(super) fn pick_default_branch(
    known: Option<String>,
    current: impl FnOnce() -> Option<String>,
    configured: impl FnOnce() -> Option<String>,
) -> DefaultBranch {
    let plain = |name: &String| is_plain_branch(name);
    if let Some(name) = known.filter(plain) {
        return DefaultBranch {
            name,
            guessed: false,
        };
    }
    if let Some(name) = current().filter(plain) {
        let guessed = !matches!(name.as_str(), "main" | "master");
        return DefaultBranch { name, guessed };
    }
    DefaultBranch {
        name: configured()
            .filter(plain)
            .unwrap_or_else(|| DEFAULT_BRANCH_FALLBACK.to_owned()),
        guessed: true,
    }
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
    render_consumer_caller_for(RULES_DX, DEFAULT_BRANCH_FALLBACK)
}

fn repo_input(repo: &str, before: &str) -> String {
    if repo == RULES_DX {
        String::new()
    } else {
        format!("{before}rules_dx_repo: \"{repo}\"\n")
    }
}

#[must_use]
#[inline]
pub(crate) fn render_consumer_caller_for(repo: &str, branch: &str) -> String {
    let repo_line = repo_input(repo, "      ");
    let body = format!(
        "name: ci\non:\n  pull_request: {{}}\n  merge_group:\n    types: [checks_requested]\n  push:\n    branches: [{branch}]\n  workflow_dispatch: {{}}\npermissions: {{}}\njobs:\n  dx:\n    uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{CONSUMER_WORKFLOW_PATH}@{CONSUMER_WORKFLOW_PIN}\n    with:\n      remote_cache: ${{{{ vars.DX_REMOTE_CACHE }}}}\n      deploy_dry_run: true\n{repo_line}    secrets:\n      BUILDBUDDY_API_KEY: ${{{{ secrets.BUILDBUDDY_API_KEY }}}}\n      REMOTE_CACHE_HEADER: ${{{{ secrets.REMOTE_CACHE_HEADER }}}}\n    permissions:\n      actions: read  # Why: the last job reads the results of the other jobs.\n      contents: read  # Why: each job checks out the repository.\n      pull-requests: write  # Why: the checks job comments its report on the pull request.\n",
    );
    with_header(Ownership::Pin, CONSUMER_CALLER, &body)
}

#[must_use]
#[inline]
pub(crate) fn render_gitlab_caller(repo: &str) -> String {
    let repo_line = repo_input(repo, "    inputs:\n      ");
    let body = format!(
        "include:\n  - remote: {GITLAB_TEMPLATE_URL}{CONSUMER_WORKFLOW_PIN}{GITLAB_TEMPLATE_PATH}\n{repo_line}"
    );
    with_header(Ownership::Pin, GITLAB_CI, &body)
}

#[must_use]
#[inline]
pub(crate) fn render_release_caller(repo: &str) -> String {
    let repo_line = repo_input(repo, "      ");
    let secrets: String = RELEASE_SECRETS
        .into_iter()
        .flat_map(|name| ["      ", name, ": ${{ secrets.", name, " }}\n"])
        .collect();
    let body = format!(
        "name: release\non:\n  push:\n    tags: ['v*']\n  workflow_dispatch:\n    inputs:\n      deployables:\n        description: 'JSON array of deployment labels to publish, in order. Empty publishes every deployment tagged release.'\n        required: false\n        default: ''\n      publish:\n        description: 'Publish after the dry run. A dispatch from a branch only plans and dry-runs; publishing needs a tag.'\n        type: boolean\n        default: false\npermissions: {{}}\njobs:\n  release:\n    uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{RELEASE_WORKFLOW_PATH}@{CONSUMER_WORKFLOW_PIN}\n    with:\n      deployables: ${{{{ inputs.deployables }}}}\n      publish: ${{{{ github.event_name != 'workflow_dispatch' || inputs.publish }}}}\n{repo_line}    secrets:\n{secrets}    permissions:\n      contents: write  # Why: github_deploy creates the GitHub release.\n      id-token: write  # Why: signing asks GitHub for a short-lived identity.\n      attestations: write  # Why: each published file gets a provenance attestation.\n      packages: write  # Why: a deployment can push to GitHub Packages.\n",
    );
    with_header(Ownership::Pin, RELEASE_CALLER, &body)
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
