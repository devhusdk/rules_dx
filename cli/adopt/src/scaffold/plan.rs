use super::editor::{EditorTools, render_editor_recommendations, render_editor_settings};
use super::workflow::{
    CONSUMER_CALLER, CONSUMER_WORKFLOW_PATH, CiProvider, DEFAULT_BRANCH_FALLBACK,
    RELEASE_WORKFLOW_PATH, detect_default_branch, existing_caller, render_consumer_caller_for,
    render_gitlab_caller, render_release_caller,
};
use super::{FileKind, ScaffoldFile, with_header};
use crate::AdoptError;
use crate::Ownership;
use crate::SourceTree;
use crate::build_output::BAZEL_LOCK;
use crate::families;
use crate::module_deps::rules_dx_repo;
use alloc::collections::BTreeSet;
use core::iter;
use dx_generate::{GITLAB_CI, generated_attributes};
use dx_module_bazel::{REPO_BAZEL, RULES_DX, respell_rules_dx};
use dx_path::state;
use dx_preset::PRESET_BAZEL_PIN;
use std::path::Path;

pub const RELEASE_CALLER: &str = ".github/workflows/release.yml";
pub const GITHUB_SETTINGS_STEPS: [&str; 5] = [
    "in GitHub branch protection, require the check `dx / dx-ci (aggregate)`, not the per-platform jobs",
    "set the Actions variable DX_REMOTE_CACHE to your remote cache URL",
    "set the Actions secret BUILDBUDDY_API_KEY for the remote cache",
    "allow Actions to create and approve pull requests (Settings, Actions, General, Workflow permissions) so dx-update and release can open PRs and auto-merge",
    "set the Actions secrets DX_UPDATE_APP_ID and DX_UPDATE_APP_PRIVATE_KEY so dx-update PRs trigger CI",
];

pub(crate) const ENVRC_CONTENT: &str = concat!(
    "# Puts the managed bin on PATH. Reloads when `dx sync` selects a new setup.\n",
    "PATH_add .cache/dx/bin\n",
    "watch_file .cache/dx/current\n",
);

pub(super) const IGNORED_DIRS: [&str; 9] = [
    "**/node_modules",
    "**/.venv",
    "**/.angular",
    "**/.astro",
    "**/.next",
    "**/.nuxt",
    "**/.output",
    "**/.svelte-kit",
    state::LOCAL_DIR,
];

const EOL_ATTRIBUTES: &str = concat!(
    "* text=auto eol=lf\n",
    "*.bat text eol=crlf\n",
    "*.cmd text eol=crlf\n",
    "*.ps1 text eol=crlf\n",
);

const DX_UPDATE_WORKFLOW: &str = include_str!("../../templates/.github/workflows/dx-update.yml");

const ROOT_BUILD: &str = "BUILD.bazel";

pub(crate) fn devcontainer_json(repo: &str) -> String {
    format!(
        concat!(
            "{{\n",
            "\t\"image\": \"mcr.microsoft.com/devcontainers/base:ubuntu@sha256:b1e3b08610ae0b2599f57c3a492eebc93d1d26dbaefb4a0bad0caa7149e4ec95\",\n",
            "\t\"features\": {{\n",
            "\t\t\"ghcr.io/devcontainers-community/features/bazel:1.2.2\": {{}}\n",
            "\t}},\n",
            "\t\"mounts\": [\n",
            "\t\t\"source=dx-bazel-cache,target=/home/vscode/.cache/bazel,type=volume\"\n",
            "\t],\n",
            "\t\"onCreateCommand\": \"sudo chown -R vscode:vscode /home/vscode/.cache\",\n",
            "\t\"postCreateCommand\": \"bazel run {dx} -- sync\"\n",
            "}}\n",
        ),
        dx = respell_rules_dx(repo, dx_families::DX),
    )
}

fn generated_patterns() -> Vec<&'static str> {
    iter::once(BAZEL_LOCK)
        .chain(dx_ecosystems::lock_files().iter().map(String::as_str))
        .collect()
}

fn gitattributes_content(provider: CiProvider) -> String {
    let attributes = generated_attributes(provider == CiProvider::Gitlab);
    let generated = generated_patterns()
        .iter()
        .flat_map(|pattern| [pattern, " ", attributes, "\n"])
        .collect::<String>();
    format!("{EOL_ATTRIBUTES}{generated}")
}

fn repo_bazel_content() -> String {
    let dirs = IGNORED_DIRS
        .iter()
        .flat_map(|dir| ["    \"", dir, "\",\n"])
        .collect::<String>();
    format!("ignore_directories([\n{dirs}])\n")
}

#[inline]
pub(crate) fn validate_init_module(module_name: &str) -> Result<String, AdoptError> {
    let module = if module_name.is_empty() {
        "my_project"
    } else {
        module_name
    };
    let mut chars = module.chars();
    let first_ok = chars
        .next()
        .is_some_and(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit());
    let rest_ok = chars.all(|ch| {
        ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == '_'
    });
    if !first_ok || !rest_ok {
        return Err(AdoptError::InitInvalidModule {
            module: module_name.to_owned(),
            reason: "module names start with [a-z0-9] and use [a-z0-9._-] only".to_owned(),
        });
    }
    Ok(module.to_owned())
}

#[inline]
pub fn plan_init_files(module_name: &str) -> Result<Vec<ScaffoldFile>, AdoptError> {
    plan_init_files_full(
        module_name,
        RULES_DX,
        DEFAULT_BRANCH_FALLBACK,
        &BTreeSet::new(),
        &EditorTools::default(),
        CiProvider::Github,
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Deployments {
    Absent,
    InBuildFiles,
    Present,
}

impl Deployments {
    fn exist(self, tree: &SourceTree) -> Result<bool, AdoptError> {
        match self {
            Self::Absent => Ok(false),
            Self::InBuildFiles => families::has_deployment(tree),
            Self::Present => Ok(true),
        }
    }
}

#[inline]
pub fn plan_init_files_at(
    root: &Path,
    module_name: &str,
    ci: Option<CiProvider>,
    deployments: Deployments,
) -> Result<Vec<ScaffoldFile>, AdoptError> {
    let provider = ci.unwrap_or_else(|| CiProvider::detect(root));
    let tree = SourceTree::settled(root);
    let branch = if provider == CiProvider::Github && root.is_dir() {
        detect_default_branch(root).name
    } else {
        DEFAULT_BRANCH_FALLBACK.to_owned()
    };
    let (extensions, tools) = if root.is_dir() {
        (
            families::file_extensions(&tree).map_err(|error| AdoptError::path_io(root, &error))?,
            EditorTools::detect(&tree)?,
        )
    } else {
        (BTreeSet::new(), EditorTools::default())
    };
    let mut files = plan_init_files_full(
        module_name,
        &rules_dx_repo(root)?,
        &branch,
        &extensions,
        &tools,
        provider,
    )?;
    if let Some(caller) = existing_caller(root).map_err(|error| AdoptError::ReadFile {
        detail: error.to_string(),
        path: ".github/workflows".to_owned(),
    })? {
        for file in &mut files {
            if file.path == CONSUMER_CALLER {
                file.path.clone_from(&caller);
            }
        }
    }
    if !root.join(RELEASE_CALLER).exists() && !deployments.exist(&tree)? {
        files.retain(|file| file.path != RELEASE_CALLER);
    }
    if !root.join("BUILD").exists() && !root.join(ROOT_BUILD).exists() {
        files.push(ScaffoldFile {
            content: with_header(Ownership::Once, ROOT_BUILD, ""),
            kind: FileKind::WriteOnce,
            path: ROOT_BUILD.to_owned(),
        });
    }
    Ok(files)
}

pub(super) fn plan_init_files_full(
    module_name: &str,
    repo: &str,
    branch: &str,
    extensions: &BTreeSet<String>,
    tools: &EditorTools,
    provider: CiProvider,
) -> Result<Vec<ScaffoldFile>, AdoptError> {
    drop(validate_init_module(module_name)?);
    let mut files = vec![
        ScaffoldFile {
            content: format!("{PRESET_BAZEL_PIN}\n"),
            kind: FileKind::BazelPin,
            path: ".bazelversion".to_owned(),
        },
        ScaffoldFile {
            content: devcontainer_json(repo),
            kind: FileKind::DevcontainerPins,
            path: ".devcontainer/devcontainer.json".to_owned(),
        },
        ScaffoldFile {
            content: with_header(Ownership::Lines, REPO_BAZEL, &repo_bazel_content()),
            kind: FileKind::RepoBazel,
            path: REPO_BAZEL.to_owned(),
        },
        ScaffoldFile {
            content: with_header(
                Ownership::Once,
                ".gitattributes",
                &gitattributes_content(provider),
            ),
            kind: FileKind::WriteOnce,
            path: ".gitattributes".to_owned(),
        },
        ScaffoldFile {
            content: with_header(Ownership::Once, ".envrc", ENVRC_CONTENT),
            kind: FileKind::WriteOnce,
            path: ".envrc".to_owned(),
        },
        ScaffoldFile {
            content: render_editor_settings(extensions, tools),
            kind: FileKind::WriteOnce,
            path: ".vscode/settings.json".to_owned(),
        },
        ScaffoldFile {
            content: render_editor_recommendations(extensions, tools),
            kind: FileKind::WriteOnce,
            path: ".vscode/extensions.json".to_owned(),
        },
    ];
    match provider {
        CiProvider::Github => files.extend(vec![
            ScaffoldFile {
                content: render_consumer_caller_for(repo, branch),
                kind: FileKind::CiPin(CONSUMER_WORKFLOW_PATH),
                path: CONSUMER_CALLER.to_owned(),
            },
            ScaffoldFile {
                content: with_header(
                    Ownership::Once,
                    ".github/workflows/dx-update.yml",
                    &respell_rules_dx(repo, DX_UPDATE_WORKFLOW),
                ),
                kind: FileKind::WriteOnce,
                path: ".github/workflows/dx-update.yml".to_owned(),
            },
            ScaffoldFile {
                content: render_release_caller(repo),
                kind: FileKind::CiPin(RELEASE_WORKFLOW_PATH),
                path: RELEASE_CALLER.to_owned(),
            },
        ]),
        CiProvider::Gitlab => files.push(ScaffoldFile {
            content: render_gitlab_caller(repo),
            kind: FileKind::GitlabPin,
            path: GITLAB_CI.to_owned(),
        }),
        CiProvider::None => {}
    }
    Ok(files)
}
