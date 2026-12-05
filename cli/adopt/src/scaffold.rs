use super::{AdoptError, DX_VERSION, release_pins};
use crate::Ownership;
use crate::families;
use alloc::collections::BTreeSet;
use dx_error::DxError;
use dx_merge::jsonc;
use dx_merge::yaml_scalar;
use dx_path::state;
use dx_process_core::capture;
use serde_json::{Value, from_str, json, to_string_pretty};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

pub(crate) const DEVCONTAINER_JSON: &str = concat!(
    "{\n",
    "  \"image\": \"mcr.microsoft.com/devcontainers/base:ubuntu@sha256:b1e3b08610ae0b2599f57c3a492eebc93d1d26dbaefb4a0bad0caa7149e4ec95\",\n",
    "  \"features\": {\n",
    "    \"ghcr.io/devcontainers-community/features/bazel:1.2.2\": {}\n",
    "  },\n",
    "  \"mounts\": [\n",
    "    \"source=dx-bazel-cache,target=/home/vscode/.cache/bazel,type=volume\"\n",
    "  ],\n",
    "  \"onCreateCommand\": \"sudo chown -R vscode:vscode /home/vscode/.cache\",\n",
    "  \"postCreateCommand\": \"tools/dx sync\"\n",
    "}\n",
);

/// Manual GitHub settings printed after init.
pub const GITHUB_SETTINGS_NOTES: [&str; 5] = [
    "next: in GitHub branch protection, require the check `dx-ci (aggregate)`, not the per-platform jobs",
    "next: set the Actions variable DX_REMOTE_CACHE to your remote cache URL",
    "next: set the Actions secret BUILDBUDDY_API_KEY for the remote cache",
    "next: allow Actions to create and approve pull requests (Settings, Actions, General, Workflow permissions) so dx-update and release can open PRs and auto-merge",
    "next: set the Actions secrets DX_UPDATE_APP_ID and DX_UPDATE_APP_PRIVATE_KEY so dx-update PRs trigger CI",
];

pub(crate) const ENVRC_CONTENT: &str = concat!(
    "# Puts the managed bin on PATH. Reloads when `dx sync` selects a new setup.\n",
    "PATH_add .dx/local/bin\n",
    "watch_file .dx/local/current\n",
);

pub(crate) const IDE_OUTPUT_BASE: &str = ".dx/local/ide/rust";

pub(crate) const IDE_CHECK_OUTPUT_BASE: &str = ".dx/local/ide/rust_check";

pub(crate) const BAZELIGNORE_LINES: [&str; 1] = [".dx/local"];

const EDITORCONFIG_CONTENT: &str = concat!(
    "root = true\n",
    "\n",
    "[*]\n",
    "end_of_line = lf\n",
    "insert_final_newline = true\n",
    "charset = utf-8\n",
    "indent_style = space\n",
    "\n",
    "[*.{rs,py,java,kt,kts,cs}]\n",
    "indent_size = 4\n",
    "\n",
    "[{BUILD,*.bzl,*.bazel,*.star,*.yaml,*.yml,*.json,*.ts,*.tsx}]\n",
    "indent_size = 2\n",
    "\n",
    "[*.go]\n",
    "indent_style = tab\n",
    "\n",
    "[{Makefile,makefile,GNUmakefile,*.mk}]\n",
    "indent_style = tab\n",
);

const GITATTRIBUTES_CONTENT: &str = concat!(
    "* text=auto eol=lf\n",
    "*.bat text eol=crlf\n",
    "*.cmd text eol=crlf\n",
    "*.ps1 text eol=crlf\n",
);

const BAZEL_EDITOR_EXTENSION: &str = "bazelbuild.vscode-bazel";

const LANGUAGE_EDITOR_EXTENSIONS: [(&str, &[&str]); 17] = [
    ("rust-lang.rust-analyzer", &[".rs"]),
    ("ms-python.python", &[".py", ".pyi"]),
    (
        "bradlc.vscode-tailwindcss",
        &[".js", ".jsx", ".ts", ".tsx", ".vue", ".svelte", ".astro"],
    ),
    ("golang.go", &[".go"]),
    (
        "llvm-vs-code-extensions.vscode-clangd",
        &[".c", ".cc", ".cpp", ".cxx", ".h", ".hh", ".hpp"],
    ),
    ("redhat.java", &[".java"]),
    ("fwcd.kotlin", &[".kt", ".kts"]),
    ("scalameta.metals", &[".scala"]),
    ("ms-dotnettools.csharp", &[".cs"]),
    ("ionide.ionide-fsharp", &[".fs", ".fsi", ".fsx"]),
    ("Dart-Code.dart-code", &[".dart"]),
    ("astro-build.astro-vscode", &[".astro"]),
    ("haskell.haskell", &[".hs"]),
    ("elixir-lsp.vscode-elixir-ls", &[".ex", ".exs"]),
    ("julialang.language-julia", &[".jl"]),
    ("ms-azuretools.vscode-bicep", &[".bicep", ".bicepparam"]),
    ("ms-vscode.cmake-tools", &[".cmake", "CMakeLists.txt"]),
];

const JS_FILES: &[&str] = &[".js", ".jsx", ".ts", ".tsx", ".vue", ".svelte", ".astro"];

const SHELL_FILES: &[&str] = &[".sh", ".bash"];

const LOCAL_BIN: &str = ".dx/local/bin";

const CSS_FILES: &[&str] = &[".css", ".scss", ".less"];

const TOOL_EDITOR_EXTENSIONS: [(&str, &str, &[&str]); 4] = [
    ("ruff", "charliermarsh.ruff", &[".py", ".pyi"]),
    ("eslint", "dbaeumer.vscode-eslint", JS_FILES),
    ("biome", "biomejs.biome", JS_FILES),
    ("stylelint", "stylelint.vscode-stylelint", CSS_FILES),
];

const TOML_EDITOR_EXTENSION: &str = "tamasfe.even-better-toml";

const TOML_ASSOCIATIONS_KEY: &str = "evenBetterToml.schema.associations";

const DX_TOML_PATTERN: &str = "/dx\\.toml$";

const DX_UPDATE_WORKFLOW: &str = include_str!("../templates/dx-update.yml");

pub(crate) const CONSUMER_WORKFLOW_OWNER: &str = "devhusdk";

pub(crate) const CONSUMER_WORKFLOW_REPO: &str = "rules_dx";

pub(crate) const CONSUMER_WORKFLOW_PATH: &str = ".github/workflows/reusable-consumer.yml";

/// Commit the consumer workflow is pinned to.
pub const CONSUMER_WORKFLOW_PIN: &str = "bc34dc821bd34f237c54ec29b4ef85b0e5c2f800";

pub(crate) const RELEASE_WORKFLOW_PATH: &str = ".github/workflows/reusable-release.yml";

pub(crate) const GITLAB_CI_PATH: &str = ".gitlab-ci.yml";

const GITLAB_TEMPLATE_URL: &str = "https://raw.githubusercontent.com/devhusdk/rules_dx/";

const GITLAB_TEMPLATE_PATH: &str = "/ci/gitlab/dx.gitlab-ci.yml";

pub(crate) const DEFAULT_BRANCH_FALLBACK: &str = "main";

const GOPLS: &str = include_str!("../../../core/quality/configs/gopls/gopls.json");

const NESTED_SETTINGS: [&str; 5] = [
    TOML_ASSOCIATIONS_KEY,
    "files.watcherExclude",
    "search.exclude",
    "ui.diagnostic.analyses",
    "eslint.options",
];

const TOOL_SETTINGS: [&[&str]; 9] = [
    &["ruff.configuration"],
    &["ruff.path"],
    &["eslint.runtime"],
    &["biome.lsp.bin"],
    &["shellcheck.executablePath"],
    &["eslint.options", "overrideConfigFile"],
    &["biome.configurationPath"],
    &["stylelint.configFile"],
    &["ui.diagnostic.staticcheck"],
];

const ROOT_BUILD: &str = "BUILD.bazel";

/// How a scaffold file is written and refreshed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    /// Lines merged into `.bazelignore`.
    Bazelignore,
    /// CI file whose workflow pin is refreshed.
    CiPin(&'static str),
    /// Devcontainer file whose image and feature pins are refreshed.
    DevcontainerPins,
    /// File regenerated on every refresh.
    Generated,
    /// GitLab CI file whose template pin is refreshed.
    GitlabPin,
    /// VS Code settings merged key by key.
    VscodeKeys,
    /// VS Code recommendations merged as a list.
    VscodeRecommendations,
    /// File written once and then left to the user.
    WriteOnce,
}

/// One file the scaffold writes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScaffoldFile {
    /// File text.
    pub content: String,
    /// How the file is written and refreshed.
    pub kind: FileKind,
    /// Path relative to the repo root.
    pub path: String,
}

/// The CI system a repo uses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CiProvider {
    /// GitHub Actions.
    Github,
    /// GitLab CI.
    Gitlab,
    /// No CI file.
    None,
}

/// Editor tool config files found at the repo root.
#[derive(Clone, Debug, Default)]
pub(crate) struct EditorTools {
    /// Biome config file name, or empty.
    pub(crate) biome_config: String,
    /// `ESLint` config file name, or empty.
    pub(crate) eslint_config: String,
    /// Ruff config file name, or empty.
    pub(crate) ruff_config: String,
    /// Tool ids the repo selects, or all when unset.
    pub(crate) selected: Option<BTreeSet<String>>,
    /// Stylelint config file name, or empty.
    pub(crate) stylelint_config: String,
}

/// Paths a scaffold run wrote or refused.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// Paths left alone because they already exist.
    pub refused: Vec<String>,
    /// Paths written.
    pub wrote: Vec<String>,
}

impl CiProvider {
    /// Picks the CI system from the files and git remote.
    #[must_use]
    #[inline]
    pub fn detect(root: &Path) -> Self {
        if root.join(GITLAB_CI_PATH).exists() {
            return Self::Gitlab;
        }
        if root.join(".github/workflows/ci.yml").exists() {
            return Self::Github;
        }
        let gitlab_remote = capture::run_checked(
            capture::git(root).args(["remote", "get-url", "origin"]),
            capture::DEFAULT_TIMEOUT,
        )
        .is_ok_and(|out| remote_is_gitlab(out.stdout_text().trim()));
        if gitlab_remote {
            Self::Gitlab
        } else {
            Self::Github
        }
    }
}

impl EditorTools {
    /// Reads the tool config files and selected tools at the root.
    ///
    /// # Errors
    /// Returns an error when the config cannot be loaded.
    #[inline]
    pub(crate) fn detect(root: &Path) -> Result<Self, AdoptError> {
        let config = dx_config::load(root).map_err(|error| AdoptError::DxConfig {
            detail: error.to_string(),
        })?;
        let root_file = |names: &[&str]| {
            names
                .iter()
                .find(|name| root.join(name).is_file())
                .map(|name| (*name).to_owned())
                .unwrap_or_default()
        };
        let selected =
            dx_generate::selected_configs(config.as_ref(), &crate::detected_families(root))
                .map_err(|error| AdoptError::DxConfig {
                    detail: error.to_string(),
                })?
                .iter()
                .map(|tool| tool.id.to_owned())
                .collect();
        Ok(Self {
            biome_config: root_file(&["biome.json", "biome.jsonc"]),
            eslint_config: root_file(&[
                "eslint.config.mjs",
                "eslint.config.js",
                "eslint.config.cjs",
                "eslint.config.ts",
            ]),
            ruff_config: root_file(&["ruff.toml", ".ruff.toml"]),
            selected: Some(selected),
            stylelint_config: root_file(&[
                ".stylelintrc.json",
                "stylelint.config.mjs",
                "stylelint.config.js",
                "stylelint.config.cjs",
            ]),
        })
    }

    fn is_selected(&self, tool: &str) -> bool {
        self.selected.as_ref().is_none_or(|ids| ids.contains(tool))
    }
}

#[inline]
pub(crate) fn with_header(ownership: Ownership, path: &str, body: &str) -> String {
    ownership
        .header(path, None)
        .map_or_else(|| body.to_owned(), |header| format!("{header}\n{body}"))
}

#[must_use]
#[inline]
pub(crate) fn bazelignore_content() -> String {
    format!("{}\n", BAZELIGNORE_LINES.join("\n"))
}

fn dx_toml_schema_url() -> String {
    format!("https://github.com/devhusdk/rules_dx/releases/download/v{DX_VERSION}/dx.schema.json")
}

fn render_editor_recommendations(extensions: &BTreeSet<String>, tools: &EditorTools) -> String {
    let mut ids = vec![BAZEL_EDITOR_EXTENSION, TOML_EDITOR_EXTENSION];
    ids.extend(
        LANGUAGE_EDITOR_EXTENSIONS
            .iter()
            .filter(|&&(_, own)| own.iter().any(|ext| extensions.contains(*ext)))
            .map(|&(id, _)| id),
    );
    ids.extend(
        TOOL_EDITOR_EXTENSIONS
            .iter()
            .filter(|&&(tool, _, own)| {
                tools.is_selected(tool) && own.iter().any(|ext| extensions.contains(*ext))
            })
            .map(|&(_, id, _)| id),
    );
    format!("{}\n", json!({ "recommendations": ids }))
}

/// Renders the `bazel_dep` line for `rules_dx`.
#[must_use]
#[inline]
pub fn render_consumer_module_setup() -> String {
    format!("bazel_dep(name = \"rules_dx\", version = \"{DX_VERSION}\")\n")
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

fn remote_is_gitlab(url: &str) -> bool {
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

#[must_use]
#[inline]
pub(crate) fn detect_default_branch(root: &Path) -> String {
    let git = |args: &[&str]| -> Option<String> {
        let out =
            capture::run_checked(capture::git(root).args(args), capture::DEFAULT_TIMEOUT).ok()?;
        Some(out.stdout_text().trim().to_owned())
    };
    let from_origin = git(&["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .and_then(|name| name.strip_prefix("origin/").map(str::to_owned))
        .filter(|name| {
            let remote_ref = format!("refs/remotes/origin/{name}");
            git(&["rev-parse", "--verify", "--quiet", &remote_ref]).is_some()
        });
    pick_default_branch(from_origin, git(&["config", "init.defaultBranch"]))
}

fn pick_default_branch(origin: Option<String>, configured: Option<String>) -> String {
    [origin, configured]
        .into_iter()
        .flatten()
        .find(|name| is_plain_branch(name))
        .unwrap_or_else(|| DEFAULT_BRANCH_FALLBACK.to_owned())
}

fn is_plain_branch(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '/'))
}

/// Renders the consumer CI caller for the default branch.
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

/// Renders the GitLab CI file.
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

fn rust_analyzer_settings(ide: &str, base: &str) -> Value {
    json!({
        "rust-analyzer.workspace.discoverConfig": {
            "command": [
                format!("{ide}/rust_analyzer/discover_bazel_rust_project.exe"),
                format!("--bazel_startup_option={base}"),
                "{arg}",
            ],
            "progressLabel": "rules_rust",
            "filesToWatch": ["BUILD", "BUILD.bazel", "MODULE.bazel", "WORKSPACE", "WORKSPACE.bazel"],
        },
        "rust-analyzer.check.overrideCommand": [
            format!("{ide}/rust_analyzer/flycheck.exe"),
            format!("--output-base=${{workspaceFolder}}/{IDE_CHECK_OUTPUT_BASE}"),
            "--saved-file",
            "$saved_file",
        ],
    })
}

fn editor_settings_value(extensions: &BTreeSet<String>, tools: &EditorTools) -> Value {
    let excludes = json!({"**/bazel-*/**": true, "**/.dx/local/ide/**": true});
    let mut settings = json!({
        "files.watcherExclude": excludes,
        "search.exclude": excludes,
        TOML_ASSOCIATIONS_KEY: {DX_TOML_PATTERN: dx_toml_schema_url()},
    });
    add_language_settings(&mut settings, extensions, tools);
    add_compiler_settings(&mut settings, extensions);
    settings
}

fn merge_when_present(
    settings: &mut Value,
    extensions: &BTreeSet<String>,
    own: &[&str],
    entries: Value,
) {
    if own.iter().any(|ext| extensions.contains(*ext))
        && let (Some(target), Some(table)) = (settings.as_object_mut(), entries.as_object())
    {
        target.extend(table.clone());
    }
}

fn add_language_settings(settings: &mut Value, extensions: &BTreeSet<String>, tools: &EditorTools) {
    let base = format!("--output_base=${{workspaceFolder}}/{IDE_OUTPUT_BASE}");
    let ide = format!("${{workspaceFolder}}/{}", dx_ide::IDE_DIR);
    let bin = |name: &str| format!("${{workspaceFolder}}/{LOCAL_BIN}/{name}");
    let owned = |root: &str, fallback: &str| {
        format!(
            "${{workspaceFolder}}/{}",
            if root.is_empty() { fallback } else { root }
        )
    };
    let mut add = |own: &[&str], entries: Value| {
        merge_when_present(settings, extensions, own, entries);
    };
    add(&[".rs"], rust_analyzer_settings(&ide, &base));
    let mut python = json!({
        "python.defaultInterpreterPath": format!("{ide}/python/python"),
        "python.analysis.extraPaths": [format!("{ide}/python/site-packages")],
    });
    if tools.is_selected("ruff")
        && let Some(map) = python.as_object_mut()
    {
        drop(map.insert(
            "ruff.configuration".to_owned(),
            owned(&tools.ruff_config, ".dx/config/ruff/base.toml").into(),
        ));
        drop(map.insert("ruff.path".to_owned(), json!([bin("ruff")])));
    }
    add(&[".py", ".pyi"], python);
    let mut js = json!({"typescript.tsdk": format!("{ide}/typescript/lib")});
    if tools.is_selected("eslint")
        && let Some(map) = js.as_object_mut()
    {
        drop(map.insert("eslint.runtime".to_owned(), bin("node").into()));
        drop(map.insert(
            "eslint.options".to_owned(),
            json!({
                "overrideConfigFile": owned(&tools.eslint_config, ".dx/config/eslint/base.mjs"),
            }),
        ));
    }
    if tools.is_selected("biome")
        && let Some(map) = js.as_object_mut()
    {
        drop(map.insert("biome.lsp.bin".to_owned(), bin("biome").into()));
        if !tools.biome_config.is_empty() {
            drop(map.insert(
                "biome.configurationPath".to_owned(),
                owned(&tools.biome_config, "").into(),
            ));
        }
    }
    add(JS_FILES, js);
    if tools.is_selected("stylelint") {
        add(
            CSS_FILES,
            json!({
                "stylelint.configFile":
                    owned(&tools.stylelint_config, ".dx/config/stylelint/base.json"),
            }),
        );
    }
    if tools.is_selected("shellcheck") {
        add(
            SHELL_FILES,
            json!({"shellcheck.executablePath": bin("shellcheck")}),
        );
    }
}

fn add_compiler_settings(settings: &mut Value, extensions: &BTreeSet<String>) {
    let ide = format!("${{workspaceFolder}}/{}", dx_ide::IDE_DIR);
    let bin = |name: &str| format!("${{workspaceFolder}}/{LOCAL_BIN}/{name}");
    let mut add = |own: &[&str], entries: Value| {
        merge_when_present(settings, extensions, own, entries);
    };
    let mut go = json!({"go.toolsManagement.checkForUpdates": "off"});
    if let (Some(target), Ok(Value::Object(view))) = (go.as_object_mut(), from_str(GOPLS)) {
        target.extend(view);
    }
    add(&[".go"], go);
    add(
        &[".c", ".cc", ".cpp", ".cxx", ".h", ".hh", ".hpp"],
        json!({
            "clangd.path": bin("clangd"),
            "clangd.arguments": [format!("--compile-commands-dir={ide}/cc")],
        }),
    );
    add(
        &[".java"],
        json!({
            "java.configuration.updateBuildConfiguration": "manual",
            "java.jdt.ls.java.home": format!("{ide}/jdk/home"),
        }),
    );
    add(
        &[".kt", ".kts"],
        json!({
            "kotlin.java.home": format!("{ide}/jdk/home"),
            "kotlin.languageServer.enabled": true,
        }),
    );
    add(
        &[".scala", ".sc"],
        json!({"metals.javaHome": format!("{ide}/jdk/home")}),
    );
    add(
        &[".cs", ".fs", ".fsi", ".fsx"],
        json!({"dotnet.dotnetPath": format!("{ide}/dotnet/root")}),
    );
}

#[must_use]
#[inline]
pub(crate) fn render_editor_settings(extensions: &BTreeSet<String>, tools: &EditorTools) -> String {
    let mut text = to_string_pretty(&editor_settings_value(extensions, tools)).unwrap_or_default();
    text.push('\n');
    text
}

fn merge_owned(kind: FileKind, existing: &str, generated: &str) -> Result<String, dx_merge::Error> {
    match kind {
        FileKind::Generated => Ok(generated.to_owned()),
        FileKind::WriteOnce | FileKind::Bazelignore => Ok(existing.to_owned()),
        FileKind::VscodeKeys => merge_vscode_keys(existing, generated),
        FileKind::VscodeRecommendations => merge_vscode_recommendations(existing, generated),
        FileKind::DevcontainerPins => {
            let wanted = jsonc::parse(generated)?;
            let current = jsonc::parse(existing)?;
            let mut text = existing.to_owned();
            let image = wanted
                .get("image")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if current
                .get("image")
                .and_then(|value| value.as_str())
                .is_some_and(|old| old != image && image_repository(old) == image_repository(image))
            {
                text = jsonc::set_keys(&text, &[(&["image"], image.into())])?;
            }
            for (feature, _) in wanted
                .get("features")
                .and_then(|value| value.as_object())
                .into_iter()
                .flatten()
            {
                let base = feature_base(feature);
                text = jsonc::rename_key(
                    &text,
                    &["features"],
                    |name| feature_base(name) == base,
                    feature,
                )?;
            }
            Ok(text)
        }
        FileKind::GitlabPin => Ok(existing
            .split_inclusive('\n')
            .map(|line| repin_gitlab_line(line, CONSUMER_WORKFLOW_PIN))
            .collect()),
        FileKind::CiPin(workflow) => {
            let action = format!("{CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{workflow}");
            Ok(yaml_scalar::set_uses_ref(
                existing,
                &action,
                CONSUMER_WORKFLOW_PIN,
            ))
        }
    }
}

fn merge_vscode_keys(existing: &str, generated: &str) -> Result<String, dx_merge::Error> {
    let value = jsonc::parse(generated)?;
    let mut pending: Vec<(Vec<&str>, Value)> = Vec::new();
    for (key, setting) in value.as_object().into_iter().flatten() {
        match setting.as_object() {
            Some(nested) if NESTED_SETTINGS.contains(&key.as_str()) => {
                for (inner, leaf) in nested {
                    pending.push((vec![key.as_str(), inner.as_str()], leaf.clone()));
                }
            }
            _ => pending.push((vec![key.as_str()], setting.clone())),
        }
    }
    let edits: Vec<(&[&str], Value)> = pending
        .iter()
        .map(|entry| (entry.0.as_slice(), entry.1.clone()))
        .collect();
    let text = jsonc::set_keys(existing, &edits)?;
    let stale: Vec<&[&str]> = TOOL_SETTINGS
        .iter()
        .copied()
        .filter(|path| !edits.iter().any(|entry| entry.0 == *path))
        .collect();
    jsonc::remove_keys(&text, &stale)
}

fn merge_vscode_recommendations(
    existing: &str,
    generated: &str,
) -> Result<String, dx_merge::Error> {
    let unwanted = jsonc::parse(existing)?
        .get("unwantedRecommendations")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    let wanted = jsonc::parse(generated)?;
    let mut text = existing.to_owned();
    for id in wanted
        .get("recommendations")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
    {
        let skipped = unwanted.iter().any(|other| {
            other.as_str().map(str::to_lowercase) == id.as_str().map(str::to_lowercase)
        });
        if !skipped {
            text = jsonc::append_missing(&text, &["recommendations"], id)?;
        }
    }
    let stale: Vec<Value> = TOOL_EDITOR_EXTENSIONS
        .iter()
        .map(|&(_, id, _)| Value::from(id))
        .filter(|id| {
            !wanted
                .get("recommendations")
                .and_then(|value| value.as_array())
                .is_some_and(|ids| ids.contains(id))
        })
        .collect();
    jsonc::remove_array_values(&text, &["recommendations"], &stale)
}

fn repin_gitlab_line(line: &str, pin: &str) -> String {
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

fn image_repository(image: &str) -> &str {
    let name = image.split_once('@').map_or(image, |(name, _)| name);
    match name.rsplit_once(':') {
        Some((repository, tag)) if !tag.contains('/') => repository,
        _ => name,
    }
}

fn feature_base(feature: &str) -> &str {
    match feature.rsplit_once(':') {
        Some((base, tag)) if !tag.contains('/') => base,
        _ => feature,
    }
}

/// Tells whether `.bazelignore` already lists the local state.
#[inline]
pub fn bazelignore_covers_dx(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.strip_prefix("./").unwrap_or(line))
        .map(|line| line.strip_suffix('/').unwrap_or(line))
        .any(|line| line == state::DX_DIR || line == state::LOCAL_DIR)
}

/// Plans the init files for a module.
///
/// # Errors
/// Returns an error when a file cannot be planned.
#[inline]
pub fn plan_init_files(module_name: &str) -> Result<Vec<ScaffoldFile>, AdoptError> {
    plan_init_files_full(
        module_name,
        DEFAULT_BRANCH_FALLBACK,
        &BTreeSet::new(),
        &EditorTools::default(),
        CiProvider::Github,
    )
}

/// Plans the init files for a module and root.
///
/// # Errors
/// Returns an error when a file cannot be planned.
#[inline]
pub fn plan_init_files_at(
    root: &Path,
    module_name: &str,
    ci: Option<CiProvider>,
) -> Result<Vec<ScaffoldFile>, AdoptError> {
    let provider = ci.unwrap_or_else(|| CiProvider::detect(root));
    let (branch, extensions, tools) = if root.is_dir() {
        (
            detect_default_branch(root),
            families::file_extensions(root),
            EditorTools::detect(root)?,
        )
    } else {
        (
            DEFAULT_BRANCH_FALLBACK.to_owned(),
            BTreeSet::new(),
            EditorTools::default(),
        )
    };
    let mut files = plan_init_files_full(module_name, &branch, &extensions, &tools, provider)?;
    if !families::has_deployment(root) {
        files.retain(|file| file.path != ".github/workflows/release.yml");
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

fn plan_init_files_full(
    module_name: &str,
    branch: &str,
    extensions: &BTreeSet<String>,
    tools: &EditorTools,
    provider: CiProvider,
) -> Result<Vec<ScaffoldFile>, AdoptError> {
    drop(validate_init_module(module_name)?);
    let mut files = vec![
        ScaffoldFile {
            content: release_pins(DX_VERSION)?.to_lines(DX_VERSION),
            kind: FileKind::Generated,
            path: ".dx/pins".to_owned(),
        },
        ScaffoldFile {
            content: DEVCONTAINER_JSON.to_owned(),
            kind: FileKind::DevcontainerPins,
            path: ".devcontainer/devcontainer.json".to_owned(),
        },
        ScaffoldFile {
            content: with_header(Ownership::Lines, ".bazelignore", &bazelignore_content()),
            kind: FileKind::Bazelignore,
            path: ".bazelignore".to_owned(),
        },
        ScaffoldFile {
            content: with_header(Ownership::Once, ".editorconfig", EDITORCONFIG_CONTENT),
            kind: FileKind::WriteOnce,
            path: ".editorconfig".to_owned(),
        },
        ScaffoldFile {
            content: with_header(Ownership::Once, ".gitattributes", GITATTRIBUTES_CONTENT),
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
            kind: FileKind::VscodeKeys,
            path: ".vscode/settings.json".to_owned(),
        },
        ScaffoldFile {
            content: render_editor_recommendations(extensions, tools),
            kind: FileKind::VscodeRecommendations,
            path: ".vscode/extensions.json".to_owned(),
        },
    ];
    match provider {
        CiProvider::Github => files.extend(vec![
            ScaffoldFile {
                content: render_consumer_caller_for(branch),
                kind: FileKind::CiPin(CONSUMER_WORKFLOW_PATH),
                path: ".github/workflows/ci.yml".to_owned(),
            },
            ScaffoldFile {
                content: with_header(
                    Ownership::Once,
                    ".github/workflows/dx-update.yml",
                    DX_UPDATE_WORKFLOW,
                ),
                kind: FileKind::WriteOnce,
                path: ".github/workflows/dx-update.yml".to_owned(),
            },
            ScaffoldFile {
                content: render_release_caller(),
                kind: FileKind::CiPin(RELEASE_WORKFLOW_PATH),
                path: ".github/workflows/release.yml".to_owned(),
            },
        ]),
        CiProvider::Gitlab => files.push(ScaffoldFile {
            content: render_gitlab_caller(),
            kind: FileKind::GitlabPin,
            path: GITLAB_CI_PATH.to_owned(),
        }),
        CiProvider::None => {}
    }
    Ok(files)
}

#[inline]
pub(crate) fn scaffold_dest_within_root(
    root: &Path,
    relative: &str,
) -> Result<PathBuf, AdoptError> {
    let mut dest = root.to_path_buf();
    let mut pushed = false;
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => {
                dest.push(part);
                pushed = true;
            }
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => {
                return Err(AdoptError::ScaffoldEscapesRoot {
                    path: relative.to_owned(),
                });
            }
        }
    }
    if !pushed {
        return Err(AdoptError::ScaffoldEscapesRoot {
            path: relative.to_owned(),
        });
    }
    ensure_physically_within(root, relative)?;
    Ok(dest)
}

fn ensure_physically_within(root: &Path, relative: &str) -> Result<(), AdoptError> {
    match dx_path::resolve_target_in_workspace(root, relative) {
        Err(error) if error.kind() == ErrorKind::InvalidInput => {
            Err(AdoptError::ScaffoldEscapesRoot {
                path: relative.to_owned(),
            })
        }
        _ => Ok(()),
    }
}

/// Checks that scaffold paths stay inside the root.
///
/// # Errors
/// Returns an error when a path leaves the root.
#[inline]
pub fn preflight_destinations(root: &Path, relatives: &[&str]) -> Result<(), AdoptError> {
    for relative in relatives {
        drop(scaffold_dest_within_root(root, relative)?);
        let parts: Vec<_> = Path::new(relative).components().collect();
        let mut current = root.to_path_buf();
        let mut shown = PathBuf::new();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            current.push(part);
            shown.push(part);
            match fs::metadata(&current) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => {
                    return Err(AdoptError::NotADirectory {
                        path: shown.to_string_lossy().replace('\\', "/"),
                    });
                }
                Err(_) => break,
            }
        }
    }
    Ok(())
}

/// Writes the scaffold files that do not exist yet.
///
/// # Errors
/// Returns an error when a file cannot be written.
#[inline]
pub fn apply_scaffold(
    root: &Path,
    files: &[ScaffoldFile],
    applied: &mut Applied,
) -> Result<(), AdoptError> {
    apply_files(root, files, applied, true)
}

/// Rewrites the pins in existing scaffold files.
///
/// # Errors
/// Returns an error when a file cannot be refreshed.
#[inline]
pub fn refresh_scaffold(
    root: &Path,
    files: &[ScaffoldFile],
    applied: &mut Applied,
) -> Result<(), AdoptError> {
    apply_files(root, files, applied, false)
}

/// Tells whether an owned file differs from its generated text.
///
/// # Errors
/// Returns an error when a file cannot be read.
#[inline]
pub fn owned_file_drift(root: &Path, file: &ScaffoldFile) -> Result<bool, DxError> {
    if file.kind == FileKind::WriteOnce {
        return Ok(false);
    }
    let existing = match fs::read_to_string(root.join(&file.path)) {
        Ok(existing) => existing,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(DxError::failure(format!("{}: {error}", file.path))),
    };
    match merge_owned(file.kind, &existing, &file.content) {
        Ok(merged) => Ok(merged != existing),
        Err(error) => Err(DxError::failure(format!("{}: {error}", file.path))),
    }
}

fn apply_files(
    root: &Path,
    files: &[ScaffoldFile],
    applied: &mut Applied,
    create_missing: bool,
) -> Result<(), AdoptError> {
    let relatives: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    preflight_destinations(root, &relatives)?;
    let mut staged = Vec::with_capacity(files.len());
    for file in files {
        staged.push(scaffold_dest_within_root(root, &file.path)?);
    }
    for (file, dest) in files.iter().zip(staged.iter()) {
        if dest.exists() {
            if file.kind == FileKind::WriteOnce {
                if create_missing {
                    applied.refused.push(file.path.clone());
                }
                continue;
            }
            merge_existing(file, dest, applied)?;
            continue;
        }
        if !create_missing {
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|error| AdoptError::CreateParent {
                detail: error.to_string(),
                parent: parent.display().to_string(),
            })?;
        }
        write_file(dest, &file.content)?;
        applied.wrote.push(file.path.clone());
    }
    Ok(())
}

fn merge_existing(
    file: &ScaffoldFile,
    dest: &Path,
    applied: &mut Applied,
) -> Result<(), AdoptError> {
    let existing = fs::read_to_string(dest).map_err(|error| AdoptError::ReadFile {
        detail: error.to_string(),
        path: dest.display().to_string(),
    })?;
    match merge_owned(file.kind, &existing, &file.content) {
        Ok(merged) if merged == existing => {}
        Ok(merged) => {
            write_file(dest, &merged)?;
            applied.wrote.push(file.path.clone());
        }
        Err(_) => applied.refused.push(file.path.clone()),
    }
    Ok(())
}

fn write_file(dest: &Path, content: &str) -> Result<(), AdoptError> {
    dx_atomic_fs::write_atomic(dest, content.as_ref()).map_err(|error| AdoptError::WriteFile {
        detail: error.to_string(),
        path: dest.display().to_string(),
    })
}

#[cfg(test)]
#[inline]
pub(crate) fn entries(
    run: impl FnOnce(&mut Applied) -> Result<(), AdoptError>,
) -> Result<Vec<String>, AdoptError> {
    let mut applied = Applied::default();
    run(&mut applied)?;
    let mut lines = applied.wrote;
    lines.extend(
        applied
            .refused
            .into_iter()
            .map(|path| format!("refused:{path}")),
    );
    Ok(lines)
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    mod symlinks {
        use crate::scaffold::tests::apply_init;
        use crate::scaffold::{entries as applied, scaffold_dest_within_root};
        use std::fs;
        use std::os::unix::fs::symlink;
        use std::path::Path;

        fn entries(dir: &Path) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(dir)
                .expect("read")
                .map(|res| {
                    res.expect("entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            names.sort();
            names
        }

        #[test]
        fn init_refuses_external_symlinked_ancestor_and_writes_nothing() {
            let scratch = dx_test_scratch::scratch("dx-adopt-symlink-out-").unwrap();
            let root = scratch.path().join("root");
            let outside = scratch.path().join("outside");
            fs::create_dir_all(&root).expect("root");
            fs::create_dir_all(&outside).expect("outside");
            symlink(&outside, root.join(".github")).expect("symlink");
            let err = applied(|sink| apply_init(&root, "demo", sink)).expect_err("escape refused");
            assert!(
                err.to_string().contains(".github/workflows/ci.yml"),
                "{err}"
            );
            assert_eq!(entries(&outside), Vec::<String>::new());
            assert_eq!(entries(&root), vec![".github".to_owned()]);
            scratch.close().expect("cleanup");
        }

        #[test]
        fn dangling_symlink_is_refused() {
            let scratch = dx_test_scratch::scratch("dx-adopt-symlink-dangling-").unwrap();
            let root = scratch.path().join("root");
            fs::create_dir_all(&root).expect("root");
            symlink(scratch.path().join("missing"), root.join(".github")).expect("symlink");
            assert!(scaffold_dest_within_root(&root, ".github/workflows/ci.yml").is_err());
            scratch.close().expect("cleanup");
        }

        #[test]
        fn internal_symlink_is_allowed() {
            let scratch = dx_test_scratch::scratch("dx-adopt-symlink-in-").unwrap();
            let root = scratch.path().join("root");
            fs::create_dir_all(root.join("real")).expect("real");
            symlink(root.join("real"), root.join(".github")).expect("symlink");
            let written =
                applied(|sink| apply_init(&root, "demo", sink)).expect("internal link allowed");
            assert!(written.contains(&".github/workflows/ci.yml".to_owned()));
            assert!(root.join("real/workflows/ci.yml").is_file());
            scratch.close().expect("cleanup");
        }
    }

    use super::{
        AdoptError, Applied, CONSUMER_WORKFLOW_OWNER, CONSUMER_WORKFLOW_PATH,
        CONSUMER_WORKFLOW_PIN, CONSUMER_WORKFLOW_REPO, CiProvider, DEVCONTAINER_JSON, DX_VERSION,
        ENVRC_CONTENT, EditorTools, FileKind, GOPLS, LANGUAGE_EDITOR_EXTENSIONS, Ownership,
        ScaffoldFile, apply_scaffold, bazelignore_content, bazelignore_covers_dx,
        detect_default_branch, editor_settings_value, entries, merge_owned, owned_file_drift,
        pick_default_branch, plan_init_files, plan_init_files_at, plan_init_files_full,
        refresh_scaffold, remote_is_gitlab, render_consumer_caller, render_consumer_caller_for,
        render_editor_recommendations, render_editor_settings, render_gitlab_caller,
        render_release_caller, validate_init_module, with_header,
    };
    use crate::build_output;
    use alloc::collections::BTreeSet;
    use dx_merge::jsonc;
    use dx_process_core::capture;
    use serde_json::{Value, from_str, json};
    use std::env;
    use std::fs;
    use std::path::Path;
    use std::process;
    #[cfg(unix)]
    use std::process::Command;

    const OLD_SHA_FOR_GITLAB: &str = "0123456789abcdef0123456789abcdef01234567";

    const OLD_SHA: &str = "0000000000000000000000000000000000000000";

    pub(super) fn apply_init(
        root: &Path,
        module_name: &str,
        applied: &mut Applied,
    ) -> Result<(), AdoptError> {
        apply_scaffold(root, &plan_init_files_at(root, module_name, None)?, applied)
    }

    #[test]
    fn init_plans_every_file() {
        let paths: Vec<String> = plan_init_files("demo")
            .expect("init plans")
            .into_iter()
            .map(|file| file.path)
            .collect();
        let mut want = [
            ".dx/pins",
            ".devcontainer/devcontainer.json",
            ".bazelignore",
            ".editorconfig",
            ".gitattributes",
            ".envrc",
            ".vscode/settings.json",
            ".vscode/extensions.json",
            ".github/workflows/ci.yml",
            ".github/workflows/dx-update.yml",
            ".github/workflows/release.yml",
        ];
        want.sort_unstable();
        let mut got: Vec<&str> = paths.iter().map(String::as_str).collect();
        got.sort_unstable();
        assert_eq!(got, want);
    }

    fn paths_for(ci: CiProvider) -> Vec<String> {
        let scratch = dx_test_scratch::scratch("dx-adopt-ci-").unwrap();
        let files = plan_init_files_at(scratch.path(), "demo", Some(ci)).expect("plans");
        scratch.close().expect("cleanup");
        files.into_iter().map(|file| file.path).collect()
    }

    #[test]
    fn gitlab_init_writes_one_ci_file_that_includes_the_pinned_template() {
        let paths = paths_for(CiProvider::Gitlab);
        assert!(paths.contains(&".gitlab-ci.yml".to_owned()));
        assert!(!paths.iter().any(|item| item.starts_with(".github/")));
        let caller = render_gitlab_caller();
        assert!(caller.contains(&format!(
            "- remote: https://raw.githubusercontent.com/devhusdk/rules_dx/{CONSUMER_WORKFLOW_PIN}/ci/gitlab/dx.gitlab-ci.yml\n"
        )));
    }

    #[test]
    fn release_caller_needs_a_deployment_in_the_tree() {
        let scratch = dx_test_scratch::scratch("dx-adopt-release-gate-").unwrap();
        let root = scratch.path();
        let has_release = |dir: &Path| {
            plan_init_files_at(dir, "demo", Some(CiProvider::Github))
                .expect("plans")
                .iter()
                .any(|file| file.path == ".github/workflows/release.yml")
        };
        assert!(!has_release(root));
        fs::write(root.join("BUILD.bazel"), "cross_deployment(name = \"x\")\n")
            .expect("build file");
        assert!(!has_release(root));
        fs::write(
            root.join("BUILD.bazel"),
            "load(\"@rules_dx//deploy:defs.bzl\", \"dx_deployment\")\n\ndx_deployment(name = \"npm\")\n",
        )
        .expect("build file");
        assert!(has_release(root));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn release_caller_counts_deploy_macros_but_not_other_deploy_rules() {
        let scratch = dx_test_scratch::scratch("dx-adopt-release-macro-").unwrap();
        let root = scratch.path();
        let has_release = |dir: &Path| {
            plan_init_files_at(dir, "demo", Some(CiProvider::Github))
                .expect("plans")
                .iter()
                .any(|file| file.path == ".github/workflows/release.yml")
        };
        fs::write(
            root.join("BUILD.bazel"),
            "load(\"@rules_dx//deploy:defs.bzl\", \"consumer_archive\", \"dx_sbom\")\n\nconsumer_archive(name = \"a\")\n\ndx_sbom(name = \"b\")\n",
        )
        .expect("build file");
        assert!(!has_release(root));
        fs::write(
            root.join("BUILD.bazel"),
            "load(\"@rules_dx//deploy:defs.bzl\", \"npm_deploy\")\n\nnpm_deploy(name = \"npm\")\n",
        )
        .expect("build file");
        assert!(has_release(root));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn no_ci_writes_no_ci_file() {
        let paths = paths_for(CiProvider::None);
        assert!(
            !paths
                .iter()
                .any(|item| item.starts_with(".github/") || item == ".gitlab-ci.yml")
        );
    }

    #[test]
    fn detection_prefers_the_ci_file_the_repo_has() {
        let scratch = dx_test_scratch::scratch("dx-adopt-detect-").unwrap();
        let root = scratch.path();
        assert_eq!(CiProvider::detect(root), CiProvider::Github);
        fs::write(root.join(".gitlab-ci.yml"), "").expect("gitlab");
        assert_eq!(CiProvider::detect(root), CiProvider::Gitlab);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn only_a_gitlab_host_means_gitlab() {
        for url in [
            "https://gitlab.com/acme/app.git",
            "git@gitlab.example.com:acme/app.git",
            "ssh://git@gitlab.internal:2222/acme/app.git",
        ] {
            assert!(remote_is_gitlab(url), "{url}");
        }
        for url in [
            "git@github.com:acme/gitlab-sync.git",
            "https://github.com/gitlab/app.git",
            "/srv/gitlab/app.git",
            "",
        ] {
            assert!(!remote_is_gitlab(url), "{url}");
        }
    }

    #[test]
    fn owned_file_drift_reports_an_unreadable_file() {
        let scratch = dx_test_scratch::scratch("dx-adopt-drift-").unwrap();
        let root = scratch.path();
        let file = ScaffoldFile {
            content: "{}\n".to_owned(),
            kind: FileKind::VscodeKeys,
            path: ".vscode/settings.json".to_owned(),
        };
        assert_eq!(owned_file_drift(root, &file), Ok(false));
        fs::create_dir_all(root.join(".vscode")).expect("dir");
        fs::write(root.join(&file.path), b"\xff\xfe").expect("bytes");
        let error = owned_file_drift(root, &file).expect_err("not UTF-8");
        assert!(
            error.message().contains(".vscode/settings.json"),
            "{error:?}"
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_gitlab_pin_moves_only_the_commit() {
        let old = render_gitlab_caller().replace(CONSUMER_WORKFLOW_PIN, OLD_SHA_FOR_GITLAB);
        let merged =
            merge_owned(FileKind::GitlabPin, &old, &render_gitlab_caller()).expect("merge");
        assert_eq!(merged, render_gitlab_caller());
    }

    #[test]
    fn release_workflow_calls_the_pinned_reusable_release() {
        let files = plan_init_files("demo").expect("init plans");
        let file = files
            .iter()
            .find(|file| file.path == ".github/workflows/release.yml")
            .expect("release scaffold");
        let uses = format!(
            "uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/.github/workflows/reusable-release.yml@{CONSUMER_WORKFLOW_PIN}"
        );
        for want in [
            "tags: ['v*']",
            "workflow_dispatch:",
            "deployables: ${{ inputs.deployables }}",
            "publish:",
            "default: false",
            "github.event_name != 'workflow_dispatch' || inputs.publish",
            uses.as_str(),
            "secrets: inherit",
            "id-token: write",
            "attestations: write",
        ] {
            assert!(file.content.contains(want), "missing {want}");
        }
    }

    #[test]
    fn dx_update_workflow_is_generic() {
        let files = plan_init_files("demo").expect("init plans");
        let file = files
            .iter()
            .find(|file| file.path == ".github/workflows/dx-update.yml")
            .expect("dx-update scaffold");
        for want in [
            "cron: \"0 4 * * *\"",
            "workflow_dispatch",
            "contents: write",
            "pull-requests: write",
            "tools/dx update --pr",
            "DX_UPDATE_APP_ID",
            "DX_UPDATE_APP_PRIVATE_KEY",
            "::warning::",
        ] {
            assert!(file.content.contains(want), "missing {want}");
        }
        for banned in ["./.github/actions", "BUILDBUDDY"] {
            assert!(!file.content.contains(banned), "found {banned}");
        }
    }

    #[test]
    fn envrc_scaffold_adds_the_managed_bin_without_running_dx() {
        let files = plan_init_files("demo").expect("init plans");
        let envrc = files
            .iter()
            .find(|file| file.path == ".envrc")
            .expect("envrc scaffold");
        assert!(envrc.content.ends_with(ENVRC_CONTENT));
        assert!(envrc.content.contains("PATH_add .dx/local/bin\n"));
        assert!(envrc.content.contains("watch_file .dx/local/current\n"));
        assert!(!envrc.content.contains("tools/dx"));
    }

    #[cfg(unix)]
    #[test]
    fn envrc_adds_the_managed_bin_without_running_the_pinned_dx() {
        let scratch = dx_test_scratch::scratch("dx-adopt-envrc-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join("tools")).expect("tools");
        fs::write(root.join(".envrc"), ENVRC_CONTENT).expect("envrc");
        let stub = root.join("tools/dx");
        dx_testing::executable_script(&stub, "#!/bin/sh\ntouch dx-ran\n");
        let script = "PATH_add() { PATH=\"$PWD/$1:$PATH\"; export PATH; }\nwatch_file() { :; }\n. ./.envrc\ns=$?\nprintf %s \"$PATH\"\nexit $s";
        let output = Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .current_dir(root)
            .env("PATH", "/fake/bin")
            .output()
            .expect("sh runs");
        let path = String::from_utf8_lossy(&output.stdout).into_owned();
        let dx_ran = root.join("dx-ran").exists();
        scratch.close().expect("cleanup");
        assert!(output.status.success(), "{}", output.status);
        assert!(path.ends_with("/.dx/local/bin:/fake/bin"), "{path}");
        assert!(!dx_ran);
    }

    #[test]
    fn devcontainer_scaffold_is_pinned_and_thin() {
        let files = plan_init_files("demo").expect("init plans");
        let scaffold = files
            .iter()
            .find(|file| file.path == ".devcontainer/devcontainer.json")
            .expect("devcontainer scaffold");
        assert_eq!(scaffold.content, DEVCONTAINER_JSON);
        let parsed: Value = from_str(&scaffold.content).expect("valid JSON");
        let image = parsed["image"].as_str().expect("image string");
        let (_, digest) = image
            .split_once("@sha256:")
            .expect("image pinned by digest");
        assert_eq!(digest.len(), 64, "{image}");
        for (feature, _) in parsed["features"].as_object().expect("features") {
            let (_, version) = feature.rsplit_once(':').expect("feature version");
            assert_eq!(version.split('.').count(), 3, "exact version: {feature}");
        }
        assert!(parsed.get("name").is_none());
        assert!(parsed["customizations"].is_null());
        assert!(
            parsed["mounts"][0]
                .as_str()
                .expect("cache mount")
                .contains("type=volume")
        );
        assert_eq!(parsed["postCreateCommand"], "tools/dx sync");
    }

    #[test]
    fn init_scaffold_covers_admitted_editors() {
        let files = plan_init_files_full(
            "demo",
            "main",
            &all_families(),
            &EditorTools::default(),
            CiProvider::Github,
        )
        .expect("init plans");
        let settings = files
            .iter()
            .find(|file| file.path == ".vscode/settings.json")
            .expect("settings scaffold");
        let parsed: Value = from_str(&settings.content).expect("valid JSON");
        assert_eq!(
            parsed["clangd.path"],
            Value::from("${workspaceFolder}/.dx/local/bin/clangd")
        );
        assert_eq!(
            parsed["clangd.arguments"],
            json!(["--compile-commands-dir=${workspaceFolder}/.dx/local/ide/cc"])
        );
        assert_eq!(
            parsed["java.configuration.updateBuildConfiguration"],
            Value::from("manual")
        );
        assert!(
            settings
                .content
                .contains("rust-analyzer.workspace.discoverConfig")
        );
        assert!(
            settings
                .content
                .contains("rust-analyzer.check.overrideCommand")
        );
        assert!(!settings.content.contains("rust-analyzer.check.command"));
        assert!(settings.content.contains("go.toolsManagement"));
        let devcontainer = files
            .iter()
            .find(|file| file.path == ".devcontainer/devcontainer.json")
            .expect("devcontainer scaffold");
        assert!(!devcontainer.content.contains("extensions"));
    }

    fn recommendations(files: &[(&str, &str)]) -> Vec<String> {
        let scratch = dx_test_scratch::scratch("dx-adopt-editor-recs-").unwrap();
        let root = scratch.path().join("root");
        for &(path, text) in files {
            let dest = root.join(path);
            fs::create_dir_all(dest.parent().expect("parent")).expect("dir");
            fs::write(dest, text).expect("file");
        }
        let plan = plan_init_files_at(&root, "demo", None).expect("init plans");
        let extensions = plan
            .iter()
            .find(|file| file.path == ".vscode/extensions.json")
            .expect("extensions scaffold");
        let parsed: Value = from_str(&extensions.content).expect("valid JSON");
        scratch.close().expect("cleanup");
        parsed["recommendations"]
            .as_array()
            .expect("array")
            .iter()
            .map(|id| id.as_str().expect("string").to_owned())
            .collect()
    }

    fn root_builds(files: &[(&str, &str)]) -> Vec<(String, FileKind)> {
        let scratch = dx_test_scratch::scratch("dx-adopt-root-build-").unwrap();
        for &(path, text) in files {
            fs::write(scratch.path().join(path), text).expect("file");
        }
        let plan = plan_init_files_at(scratch.path(), "demo", None).expect("init plans");
        scratch.close().expect("cleanup");
        plan.into_iter()
            .filter(|file| file.path == "BUILD.bazel")
            .map(|file| (file.content, file.kind))
            .collect()
    }

    #[test]
    fn init_writes_a_root_build_once_when_there_is_none() {
        assert_eq!(
            root_builds(&[("README.md", "hi\n")]),
            [(
                with_header(Ownership::Once, "BUILD.bazel", ""),
                FileKind::WriteOnce
            )]
        );
    }

    #[test]
    fn staged_release_consumer_is_a_generate_fixed_point() {
        let template_path = env::var("DX_CONSUMER_TEMPLATE").expect("template path");
        let lib_path = env::var("DX_CONSUMER_LIB").expect("lib path");
        let template = fs::read_to_string(template_path).expect("template");
        let scratch = dx_test_scratch::scratch("dx-adopt-consumer-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join("src")).expect("src dir");
        fs::write(root.join("BUILD.bazel"), &template).expect("root build");
        let _: u64 = fs::copy(lib_path, root.join("src/lib.rs")).expect("lib");
        fs::write(
            root.join("MODULE.bazel"),
            "module(name = \"dx_release_consumer\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n",
        )
        .expect("module");
        let files = plan_init_files_at(root, "dx_release_consumer", None).expect("plan");
        apply_scaffold(root, &files, &mut Applied::default()).expect("apply");
        assert_eq!(
            fs::read_to_string(root.join("BUILD.bazel")).expect("build"),
            template,
            "init rewrote the root BUILD.bazel"
        );
        let planned = dx_generate::plan(root, &mut crate::detected_families).expect("generate");
        if let Some(build) = planned.get("BUILD.bazel") {
            assert_eq!(
                String::from_utf8_lossy(build),
                template,
                "generate would rewrite the root BUILD.bazel"
            );
        }
        assert!(
            crate::unlocked_manifests(root)
                .expect("unlocked")
                .is_empty(),
            "generate would seed a lock file"
        );
        let hubs = crate::plan_lock_hubs(root).expect("lock hubs");
        assert!(hubs.edit.is_none(), "generate would wire lock labels");
        for entry in &planned {
            let target = root.join(entry.0);
            fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
            fs::write(target, entry.1).expect("write generated file");
        }
        let gazelle = dx_testing::env_file("DX_GAZELLE");
        let repo_root = format!("-repo_root={}", root.display());
        let dir = root.to_string_lossy().into_owned();
        let run = dx_testing::run(&gazelle, &[repo_root.as_str(), dir.as_str()], &[])
            .expect("gazelle runs");
        assert!(run.status.success(), "{}", run.combined());
        assert_eq!(
            fs::read_to_string(root.join("BUILD.bazel")).expect("build"),
            template,
            "gazelle rewrote the root BUILD.bazel"
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn init_keeps_an_existing_root_build() {
        assert_eq!(
            root_builds(&[("BUILD", "")]),
            Vec::<(String, FileKind)>::new()
        );
        assert_eq!(
            root_builds(&[("BUILD.bazel", "")]),
            Vec::<(String, FileKind)>::new()
        );
    }

    #[test]
    fn init_plans_one_empty_root_build_next_to_sources() {
        let builds = root_builds(&[("main.py", "print(1)\n")]);
        assert_eq!(builds.len(), 1);
        assert!(!builds[0].0.contains("exports_files(["));
    }

    #[test]
    fn python_only_repo_recommends_bazel_and_python() {
        assert_eq!(
            recommendations(&[("app/main.py", "print(1)\n")]),
            [
                "bazelbuild.vscode-bazel",
                "tamasfe.even-better-toml",
                "ms-python.python",
                "charliermarsh.ruff"
            ]
        );
    }

    #[test]
    fn repo_without_sources_recommends_bazel_and_toml() {
        assert_eq!(
            recommendations(&[("README.md", "hi\n")]),
            ["bazelbuild.vscode-bazel", "tamasfe.even-better-toml"]
        );
    }

    #[test]
    fn every_language_in_the_tree_gets_its_extension() {
        let files = [
            ("a.rs", ""),
            ("b.go", ""),
            ("c.cpp", ""),
            ("d.java", ""),
            ("e.kt", ""),
            ("f.scala", ""),
            ("g.cs", ""),
            ("h.fsx", ""),
            ("i.tsx", ""),
        ];
        let got = recommendations(&files);
        assert!(got.contains(&"biomejs.biome".to_owned()));
        assert_eq!(got[0], "bazelbuild.vscode-bazel");
        assert!(got.contains(&"rust-lang.rust-analyzer".to_owned()));
        assert!(got.contains(&"ionide.ionide-fsharp".to_owned()));
        assert!(!got.contains(&"ms-python.python".to_owned()));
    }

    #[test]
    fn newer_languages_get_their_extension() {
        let files = [
            ("a.dart", ""),
            ("b.astro", ""),
            ("c.hs", ""),
            ("d.exs", ""),
            ("e.jl", ""),
            ("f.bicep", ""),
            ("g.cmake", ""),
        ];
        let got = recommendations(&files);
        for id in [
            "Dart-Code.dart-code",
            "astro-build.astro-vscode",
            "haskell.haskell",
            "elixir-lsp.vscode-elixir-ls",
            "julialang.language-julia",
            "ms-azuretools.vscode-bicep",
            "ms-vscode.cmake-tools",
        ] {
            assert!(got.contains(&id.to_owned()), "{id} missing from {got:?}");
        }
    }

    #[test]
    fn cmake_lists_alone_brings_the_cmake_extension() {
        let got = recommendations(&[("lib/CMakeLists.txt", "")]);
        assert!(got.contains(&"ms-vscode.cmake-tools".to_owned()), "{got:?}");
    }

    #[test]
    fn apply_init_writes_absent_only_and_refuses_existing() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(&root).expect("tmp");
        let first = entries(|sink| apply_init(&root, "demo", sink)).expect("init");
        assert!(first.iter().any(|item| item == ".dx/pins"));
        assert!(root.join(".dx/pins").exists());
        fs::write(root.join(".envrc"), "custom\n").expect("custom");
        let second = entries(|sink| apply_init(&root, "demo", sink)).expect("init again");
        assert!(second.iter().any(|item| item == "refused:.envrc"));
        assert_eq!(
            fs::read_to_string(root.join(".envrc")).expect("read"),
            "custom\n"
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn editorconfig_and_gitattributes_are_written_once() {
        let scratch = dx_test_scratch::scratch("dx-adopt-editor-files-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(&root).expect("tmp");
        let first = entries(|sink| apply_init(&root, "demo", sink)).expect("init");
        for path in [".editorconfig", ".gitattributes"] {
            assert!(first.iter().any(|item| item == path), "{path}");
        }
        fs::write(root.join(".editorconfig"), "mine\n").expect("custom");
        let second = entries(|sink| apply_init(&root, "demo", sink)).expect("init again");
        assert!(second.iter().any(|item| item == "refused:.editorconfig"));
        assert_eq!(
            fs::read_to_string(root.join(".editorconfig")).expect("read"),
            "mine\n"
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn scaffolded_eol_and_indent_rules_match_the_formatters() {
        let files = plan_init_files("demo").expect("init plans");
        let text = |path: &str| {
            files
                .iter()
                .find(|file| file.path == path)
                .expect(path)
                .content
                .clone()
        };
        let attributes = text(".gitattributes");
        for line in [
            "* text=auto eol=lf",
            "*.bat text eol=crlf",
            "*.cmd text eol=crlf",
            "*.ps1 text eol=crlf",
        ] {
            assert!(attributes.lines().any(|row| row == line), "{line}");
        }
        let editorconfig = text(".editorconfig");
        assert!(editorconfig.contains("end_of_line = lf\n"));
        assert!(editorconfig.contains("[*.go]\nindent_style = tab\n"));
        assert!(
            editorconfig.contains("[{Makefile,makefile,GNUmakefile,*.mk}]\nindent_style = tab\n")
        );
    }

    #[test]
    fn the_version_pin_is_generated_and_rewritten_when_stale() {
        let scratch = dx_test_scratch::scratch("dx-adopt-init-pin-").unwrap();
        let root = scratch.path().to_path_buf();
        let pin = root.join(".dx/pins");
        let _unused: Vec<String> = entries(|sink| apply_init(&root, "demo", sink)).expect("init");
        let expected = crate::release_pins(DX_VERSION)
            .expect("pins")
            .to_lines(DX_VERSION);
        assert_eq!(fs::read_to_string(&pin).expect("read"), expected);
        fs::write(&pin, "0.0.0\n").expect("stale");
        let again = entries(|sink| apply_init(&root, "demo", sink)).expect("init again");
        assert!(again.iter().any(|item| item == ".dx/pins"));
        assert_eq!(fs::read_to_string(&pin).expect("read"), expected);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn init_module_names_are_lowercase_module_shaped() {
        assert_eq!(validate_init_module("").expect("default"), "my_project");
        for valid in ["demo", "my_project", "a.b-c_d", "x"] {
            assert_eq!(
                validate_init_module(valid).expect("valid"),
                valid,
                "{valid}"
            );
        }
        for hostile in [
            "MyApp",
            "UPPER",
            "-lead",
            "has space",
            "with/slash",
            "with\nnewline",
            "with\"quote",
            "semi;colon",
        ] {
            assert!(
                validate_init_module(hostile).is_err(),
                "{hostile:?} must not be a module"
            );
            assert!(
                plan_init_files(hostile).is_err(),
                "{hostile:?} must not plan"
            );
        }
        assert_eq!(
            validate_init_module("9lives").expect("leading digit"),
            "9lives"
        );
        assert_eq!(
            validate_init_module("Bad Name").unwrap_err().to_string(),
            "invalid module name for dx init: \"Bad Name\": module names start with [a-z0-9] and use [a-z0-9._-] only"
        );
    }

    #[test]
    fn init_module_names_never_become_the_workflow_owner() {
        let uses = format!(
            "uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{CONSUMER_WORKFLOW_PATH}@{CONSUMER_WORKFLOW_PIN}"
        );
        for module in ["demo", "my_project", "a.b-c_d"] {
            let files = plan_init_files(module).expect("init plans");
            let ci = files
                .iter()
                .find(|file| file.path == ".github/workflows/ci.yml")
                .expect("ci scaffold");
            assert_eq!(ci.content, render_consumer_caller(), "{module}");
            let line = ci
                .content
                .lines()
                .find(|line| line.trim_start().starts_with("uses:"))
                .expect("caller has a uses line");
            assert_eq!(line.trim(), uses, "{module}");
            assert!(
                !line.contains(module),
                "module name must not guess the workflow owner: {line}"
            );
        }
    }

    #[test]
    fn default_branch_prefers_origin_then_config_then_main() {
        let pick = pick_default_branch;
        assert_eq!(pick(Some("trunk".into()), Some("dev".into())), "trunk");
        assert_eq!(pick(None, Some("dev".into())), "dev");
        assert_eq!(pick(None, None), "main");
        assert_eq!(pick(Some("a b".into()), Some(String::new())), "main");
    }

    #[test]
    fn detects_default_branch_from_git_config_and_falls_back() {
        let dir = env::temp_dir().join(format!("dx-adopt-branch-{}", process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let git = |args: &[&str]| {
            capture::run_checked(capture::git(&dir).args(args), capture::DEFAULT_TIMEOUT).is_ok()
        };
        if git(&["init", "-q"]) && git(&["config", "init.defaultBranch", "trunk"]) {
            assert_eq!(detect_default_branch(&dir), "trunk");
            assert!(render_consumer_caller_for("trunk").contains("branches: [trunk]"));
        }
        dx_atomic_fs::discard_dir(&dir);
        assert_eq!(
            detect_default_branch(Path::new("/nonexistent-dx-dir")),
            "main"
        );
    }

    #[test]
    fn ignores_origin_head_pointing_at_missing_branch() {
        let dir = env::temp_dir().join(format!("dx-adopt-stale-head-{}", process::id()));
        dx_atomic_fs::discard_dir(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        let git = |args: &[&str]| {
            capture::run_checked(capture::git(&dir).args(args), capture::DEFAULT_TIMEOUT).is_ok()
        };
        if git(&["init", "-q"])
            && git(&["config", "init.defaultBranch", "trunk"])
            && git(&[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/master",
            ])
        {
            assert_eq!(detect_default_branch(&dir), "trunk");
        }
        dx_atomic_fs::discard_dir(&dir);
    }

    #[test]
    fn caller_leaves_reusable_defaults_out() {
        let caller = render_consumer_caller();
        assert!(!caller.contains("platforms:"), "{caller}");
    }

    #[test]
    fn generated_caller_pin_is_newer_than_the_one_without_affected_on_pr() {
        assert_ne!(
            CONSUMER_WORKFLOW_PIN,
            "e97ab7b550d08e047c35edc5f50c7d242227842f"
        );
    }

    #[test]
    fn generated_caller_carries_the_required_inputs_permissions_and_secrets() {
        let caller = render_consumer_caller();
        let pin_ok = CONSUMER_WORKFLOW_PIN.len() == 40
            && CONSUMER_WORKFLOW_PIN
                .chars()
                .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch));
        assert!(pin_ok, "caller must pin a full lowercase commit SHA");
        assert!(
            caller.contains(&format!(
                "uses: {CONSUMER_WORKFLOW_OWNER}/{CONSUMER_WORKFLOW_REPO}/{CONSUMER_WORKFLOW_PATH}@{CONSUMER_WORKFLOW_PIN}"
            )),
            "{caller}"
        );
        for required in [
            "merge_group:\n    types: [checks_requested]",
            "with:\n      remote_cache: ${{ vars.DX_REMOTE_CACHE }}\n      deploy_dry_run: true",
            "secrets:\n      BUILDBUDDY_API_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}",
            "permissions:",
            "actions: read",
            "contents: write",
            "pull-requests: write",
        ] {
            assert!(
                caller.contains(required),
                "caller lacks {required}: {caller}"
            );
        }
        assert!(
            !caller.contains("  checks: "),
            "caller grants checks: {caller}"
        );
        assert!(!caller.contains("<reviewed-commit>"), "{caller}");
    }

    fn all_families() -> BTreeSet<String> {
        LANGUAGE_EDITOR_EXTENSIONS
            .iter()
            .flat_map(|&(_, own)| own.iter().map(|ext| (*ext).to_owned()))
            .collect()
    }

    #[test]
    fn editor_settings_are_pretty_and_only_for_the_repo_families() {
        let java: BTreeSet<String> = [".java".to_owned()].into();
        let text = render_editor_settings(&java, &EditorTools::default());
        assert!(text.lines().count() > 5, "{text}");
        for absent in ["clangd", "python", "rust-analyzer", "typescript", "kotlin"] {
            assert!(!text.contains(absent), "{absent} in {text}");
        }
        assert!(text.contains("java.jdt.ls.java.home"), "{text}");
        assert!(text.contains("search.exclude"), "{text}");
    }

    #[test]
    fn go_files_get_the_gopls_view() {
        let go: BTreeSet<String> = [".go".to_owned()].into();
        let settings: Value =
            from_str(&render_editor_settings(&go, &EditorTools::default())).expect("json");
        assert_eq!(settings["ui.diagnostic.staticcheck"], true);
        assert_eq!(settings["ui.diagnostic.analyses"]["shadow"], true);
        assert!(settings.get("go.vetFlags").is_none());
        let none = render_editor_settings(&BTreeSet::new(), &EditorTools::default());
        assert!(!none.contains("ui.diagnostic"), "{none}");
    }

    #[test]
    fn broken_dx_toml_is_an_error() {
        let root = dx_test_scratch::scratch("broken-dx-toml").unwrap();
        fs::write(root.path().join("dx.toml"), "schema_version = [").expect("write");
        let error = EditorTools::detect(root.path()).expect_err("broken");
        assert!(error.to_string().starts_with("dx.toml: "), "{error}");
        let plan_error = plan_init_files_at(root.path(), "demo", None).expect_err("broken");
        assert!(
            plan_error.to_string().starts_with("dx.toml: "),
            "{plan_error}"
        );
    }

    #[test]
    fn ruff_configuration_follows_the_root_file() {
        let root = dx_test_scratch::scratch("ruff-config").unwrap();
        fs::write(root.path().join("app.py"), "").expect("write");
        let none = EditorTools::detect(root.path()).expect("detect");
        assert_eq!(none.ruff_config, "");
        let py: BTreeSet<String> = [".py".to_owned()].into();
        let settings: Value = from_str(&render_editor_settings(&py, &none)).expect("json");
        assert_eq!(
            settings["ruff.configuration"],
            "${workspaceFolder}/.dx/config/ruff/base.toml"
        );
        fs::write(root.path().join("ruff.toml"), "").expect("write");
        let tools = EditorTools::detect(root.path()).expect("detect");
        assert_eq!(tools.ruff_config, "ruff.toml");
        let settings_with: Value = from_str(&render_editor_settings(&py, &tools)).expect("json");
        assert_eq!(
            settings_with["ruff.configuration"],
            "${workspaceFolder}/ruff.toml"
        );
    }

    fn tree(extensions: &[&str]) -> BTreeSet<String> {
        extensions.iter().map(|ext| (*ext).to_owned()).collect()
    }

    fn settings_of(extensions: &[&str], tools: &EditorTools) -> Value {
        from_str(&render_editor_settings(&tree(extensions), tools)).expect("json")
    }

    #[test]
    fn eslint_stylelint_and_biome_follow_root_files_or_the_base() {
        let base = settings_of(&[".ts", ".css"], &EditorTools::default());
        assert_eq!(
            base["eslint.options"]["overrideConfigFile"],
            "${workspaceFolder}/.dx/config/eslint/base.mjs"
        );
        assert_eq!(
            base["stylelint.configFile"],
            "${workspaceFolder}/.dx/config/stylelint/base.json"
        );
        assert!(base.get("biome.configurationPath").is_none());
        let tools = EditorTools {
            biome_config: "biome.json".to_owned(),
            eslint_config: "eslint.config.js".to_owned(),
            stylelint_config: ".stylelintrc.json".to_owned(),
            ..EditorTools::default()
        };
        let root = settings_of(&[".ts", ".css"], &tools);
        assert_eq!(
            root["eslint.options"]["overrideConfigFile"],
            "${workspaceFolder}/eslint.config.js"
        );
        assert_eq!(
            root["stylelint.configFile"],
            "${workspaceFolder}/.stylelintrc.json"
        );
        assert_eq!(
            root["biome.configurationPath"],
            "${workspaceFolder}/biome.json"
        );
        let ts_only = settings_of(&[".ts"], &tools);
        assert!(ts_only.get("stylelint.configFile").is_none());
    }

    #[test]
    fn deselected_tools_lose_their_keys_and_recommendations() {
        let all = EditorTools::default();
        let only_ruff = EditorTools {
            selected: Some(["ruff".to_owned()].into()),
            ..EditorTools::default()
        };
        let files = tree(&[".py", ".ts", ".css"]);
        let before = render_editor_settings(&files, &all);
        let after = render_editor_settings(&files, &only_ruff);
        assert!(!after.contains("eslint.options") && !after.contains("stylelint.configFile"));
        let user = before.replacen('{', "{\n  \"mine\": 1,", 1);
        let merged = merge_owned(FileKind::VscodeKeys, &user, &after).expect("merge");
        let parsed: Value = from_str(&merged).expect("json");
        assert_eq!(parsed["mine"], 1i32);
        assert!(parsed.get("stylelint.configFile").is_none());
        assert!(parsed["eslint.options"].get("overrideConfigFile").is_none());
        assert!(parsed.get("ruff.configuration").is_some());
        assert_eq!(
            merge_owned(FileKind::VscodeKeys, &merged, &after).expect("merge"),
            merged
        );
        let recs = render_editor_recommendations(&files, &only_ruff);
        assert!(recs.contains("charliermarsh.ruff"), "{recs}");
        assert!(
            !recs.contains("eslint") && !recs.contains("stylelint"),
            "{recs}"
        );
        let recs_all = render_editor_recommendations(&files, &all);
        assert!(recs_all.contains("dbaeumer.vscode-eslint"), "{recs_all}");
    }

    #[test]
    fn editor_files_point_dx_toml_at_the_pinned_schema() {
        let files = tree(&[".rs"]);
        let recs: Value = from_str(&render_editor_recommendations(
            &files,
            &EditorTools::default(),
        ))
        .expect("json");
        assert!(
            recs["recommendations"]
                .as_array()
                .expect("array")
                .contains(&"tamasfe.even-better-toml".into())
        );
        let settings = render_editor_settings(&files, &EditorTools::default());
        let parsed: Value = from_str(&settings).expect("json");
        let url = parsed["evenBetterToml.schema.associations"]["/dx\\.toml$"]
            .as_str()
            .expect("url");
        assert!(url.contains(&format!("/v{DX_VERSION}/")), "{url}");
        assert!(url.ends_with("/dx.schema.json"), "{url}");
        let user = r#"{"evenBetterToml.schema.associations": {"mine": "x"}}"#;
        let merged = merge_owned(FileKind::VscodeKeys, user, &settings).expect("merge");
        let merged_json: Value = from_str(&merged).expect("json");
        assert_eq!(
            merged_json["evenBetterToml.schema.associations"]["mine"],
            "x"
        );
        assert_eq!(
            merged_json["evenBetterToml.schema.associations"]["/dx\\.toml$"],
            url
        );
    }

    #[test]
    fn deselected_tools_leave_the_recommendations_on_merge() {
        let files = tree(&[".py", ".ts", ".css"]);
        let all = render_editor_recommendations(&files, &EditorTools::default());
        let only_ruff = EditorTools {
            selected: Some(["ruff".to_owned()].into()),
            ..EditorTools::default()
        };
        let after = render_editor_recommendations(&files, &only_ruff);
        let user = all.replacen('[', "[\"mine.ext\",", 1);
        let merged = merge_owned(FileKind::VscodeRecommendations, &user, &after).expect("merge");
        assert!(merged.contains("mine.ext"), "{merged}");
        assert!(merged.contains("charliermarsh.ruff"), "{merged}");
        for gone in ["eslint", "stylelint", "biome"] {
            assert!(!merged.contains(gone), "{gone} in {merged}");
        }
        assert_eq!(
            merge_owned(FileKind::VscodeRecommendations, &merged, &after).expect("merge"),
            merged
        );
    }

    #[test]
    fn gopls_analyses_merge_without_dropping_user_entries() {
        let existing = "{\"ui.diagnostic.analyses\": {\"mine\": true, \"ST1000\": true}}";
        let generated = "{\"ui.diagnostic.analyses\": {\"ST1000\": false}}";
        let merged = merge_owned(FileKind::VscodeKeys, existing, generated).expect("merge");
        let parsed: Value = from_str(&merged).expect("json");
        assert_eq!(parsed["ui.diagnostic.analyses"]["mine"], true);
        assert_eq!(parsed["ui.diagnostic.analyses"]["ST1000"], false);
        assert_eq!(
            merge_owned(FileKind::VscodeKeys, &merged, generated).expect("merge"),
            merged
        );
    }

    #[test]
    fn editor_settings_use_plugin_paths() {
        let settings = render_editor_settings(&all_families(), &EditorTools::default());
        let parsed: Value = from_str(&settings).expect("valid JSON");
        assert_eq!(
            parsed["python.defaultInterpreterPath"],
            Value::from("${workspaceFolder}/.dx/local/ide/python/python")
        );
        assert_eq!(
            parsed["clangd.path"],
            Value::from("${workspaceFolder}/.dx/local/bin/clangd")
        );
        assert!(settings.ends_with('\n'), "{settings}");
        for key in [
            "rust-analyzer.workspace.discoverConfig",
            "typescript.tsdk",
            "go.toolsManagement.checkForUpdates",
            "clangd.arguments",
            "java.configuration.updateBuildConfiguration",
            "java.jdt.ls.java.home",
            "kotlin.java.home",
            "kotlin.languageServer.enabled",
            "metals.javaHome",
            "dotnet.dotnetPath",
        ] {
            assert!(settings.contains(key), "lost {key}");
        }
    }

    #[test]
    fn selected_tools_point_at_the_synced_binaries() {
        let mut files = all_families();
        let _: bool = files.insert(".sh".to_owned());
        let value = editor_settings_value(&files, &EditorTools::default());
        let bin = "${workspaceFolder}/.dx/local/bin";
        assert_eq!(value["ruff.path"], json!([format!("{bin}/ruff")]));
        assert_eq!(value["biome.lsp.bin"], format!("{bin}/biome"));
        assert_eq!(
            value["shellcheck.executablePath"],
            format!("{bin}/shellcheck")
        );
        assert_eq!(value["clangd.path"], format!("{bin}/clangd"));
        assert_eq!(value["eslint.runtime"], format!("{bin}/node"));
        let tools = EditorTools {
            selected: Some(BTreeSet::new()),
            ..EditorTools::default()
        };
        let value_none = editor_settings_value(&files, &tools);
        for key in [
            "ruff.path",
            "eslint.runtime",
            "biome.lsp.bin",
            "shellcheck.executablePath",
        ] {
            assert!(value_none.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn extensions_read_the_config_dx_check_reads() {
        let mut files = all_families();
        let _: bool = files.insert(".sh".to_owned());
        let base = editor_settings_value(&files, &EditorTools::default());
        assert_eq!(
            base["ruff.configuration"],
            "${workspaceFolder}/.dx/config/ruff/base.toml"
        );
        let tools = EditorTools {
            eslint_config: "eslint.config.mjs".to_owned(),
            ruff_config: "ruff.toml".to_owned(),
            ..EditorTools::default()
        };
        let root = editor_settings_value(&files, &tools);
        assert_eq!(root["ruff.configuration"], "${workspaceFolder}/ruff.toml");
        assert_eq!(
            root["eslint.options"]["overrideConfigFile"],
            "${workspaceFolder}/eslint.config.mjs"
        );
        let gopls: Value = from_str(GOPLS).expect("gopls json");
        for (key, view) in gopls.as_object().into_iter().flatten() {
            assert_eq!(&root[key.as_str()], view, "{key}");
        }
    }

    #[test]
    fn scala_workspace_gets_metals_java_home() {
        let extensions = BTreeSet::from([".scala".to_owned()]);
        let value = editor_settings_value(&extensions, &EditorTools::default());
        assert_eq!(
            value["metals.javaHome"],
            Value::from("${workspaceFolder}/.dx/local/ide/jdk/home")
        );
        assert!(value.get("java.jdt.ls.java.home").is_none());
    }

    #[test]
    fn editor_settings_point_only_at_plugin_outputs() {
        let value = editor_settings_value(&all_families(), &EditorTools::default());
        let base = format!("${{workspaceFolder}}/{}/", dx_ide::IDE_DIR);
        for key in [
            "python.defaultInterpreterPath",
            "typescript.tsdk",
            "java.jdt.ls.java.home",
            "kotlin.java.home",
            "metals.javaHome",
            "dotnet.dotnetPath",
        ] {
            let path = value[key].as_str().expect(key);
            let rel = path.strip_prefix(&base).expect(path);
            assert!(dx_ide::OUTPUTS.contains(&rel), "{path}");
        }
        for command in [
            &value["rust-analyzer.workspace.discoverConfig"]["command"][0],
            &value["rust-analyzer.check.overrideCommand"][0],
        ] {
            let path = command.as_str().expect("rust command");
            let rel = path.strip_prefix(&base).expect(path);
            assert!(dx_ide::OUTPUTS.contains(&rel), "{path}");
        }
        let extra = value["python.analysis.extraPaths"][0]
            .as_str()
            .expect("extraPaths");
        let rel_extra = extra.strip_prefix(&base).expect(extra);
        assert!(dx_ide::OUTPUTS.contains(&rel_extra), "{extra}");
        let arg = value["clangd.arguments"][0].as_str().expect("arguments");
        let dir = arg.strip_prefix("--compile-commands-dir=").expect(arg);
        let rel_cc = dir.strip_prefix(&base).expect(dir);
        assert!(dx_ide::OUTPUTS.contains(&rel_cc), "{arg}");
    }

    #[test]
    fn rust_analyzer_settings_match_rules_rust_setup_shape() {
        let excludes = json!({"**/bazel-*/**": true, "**/.dx/local/ide/**": true});
        let discover_argv = json!([
            "${workspaceFolder}/.dx/local/ide/rust_analyzer/discover_bazel_rust_project.exe",
            "--bazel_startup_option=--output_base=${workspaceFolder}/.dx/local/ide/rust",
            "{arg}"
        ]);
        let check_argv = json!([
            "${workspaceFolder}/.dx/local/ide/rust_analyzer/flycheck.exe",
            "--output-base=${workspaceFolder}/.dx/local/ide/rust_check",
            "--saved-file",
            "$saved_file"
        ]);
        let parsed: Value = from_str(&render_editor_settings(
            &all_families(),
            &EditorTools::default(),
        ))
        .expect("json");
        let discover = &parsed["rust-analyzer.workspace.discoverConfig"];
        assert_eq!(discover["command"], discover_argv);
        assert_eq!(discover["progressLabel"], "rules_rust");
        assert_eq!(
            discover["filesToWatch"],
            json!([
                "BUILD",
                "BUILD.bazel",
                "MODULE.bazel",
                "WORKSPACE",
                "WORKSPACE.bazel"
            ])
        );
        assert_eq!(parsed["rust-analyzer.check.overrideCommand"], check_argv);
        assert_eq!(parsed["files.watcherExclude"], excludes);
        assert_eq!(parsed["search.exclude"], excludes);
        assert!(parsed.get("rust-analyzer.check.command").is_none());
    }

    #[test]
    fn bazelignore_covers_dx_table() {
        for (text, covered) in [
            ("", false),
            (".dx\n", true),
            (".dx/\n", true),
            ("./.dx\n", true),
            ("  .dx  \n", true),
            (".dx/local/ide\n", false),
            ("node_modules\n.dx/\n", true),
            ("# .dx\n", false),
            (".dx/local\n", true),
            (".dxx\n", false),
            ("node_modules\n", false),
        ] {
            assert_eq!(bazelignore_covers_dx(text), covered, "{text:?}");
        }
        let content = bazelignore_content();
        assert!(bazelignore_covers_dx(&content));
        let listed: Vec<&str> = content.lines().collect();
        for line in build_output::IGNORE_LINES {
            if let Some(dir) = line
                .strip_prefix("/.dx/")
                .and_then(|rest| rest.strip_suffix('/'))
            {
                assert!(listed.contains(&format!(".dx/{dir}").as_str()), "{dir}");
            }
        }
        assert!(
            !listed
                .iter()
                .any(|line| line.starts_with(".dx/config") || *line == ".dx/pins")
        );
    }

    #[test]
    fn init_scaffold_editor_settings_come_from_render() {
        let files = plan_init_files("demo").expect("init plans");
        let settings = files
            .iter()
            .find(|file| file.path == ".vscode/settings.json")
            .expect("settings file");
        assert_eq!(
            settings.content,
            render_editor_settings(&BTreeSet::new(), &EditorTools::default())
        );
    }

    #[test]
    fn apply_init_writes_nothing_for_invalid_modules() {
        for hostile in ["Bad Name", "../evil", "with\nnewline"] {
            let scratch = dx_test_scratch::scratch("dx-adopt-init-reject-").unwrap();
            let root = scratch.path().to_path_buf();
            fs::write(root.join("sentinel"), "stay").expect("sentinel");
            assert!(
                entries(|sink| apply_init(&root, hostile, sink)).is_err(),
                "{hostile:?} must fail"
            );
            let mut entries: Vec<String> = Vec::new();
            for entry in fs::read_dir(&root).expect("read") {
                entries.push(
                    entry
                        .expect("entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            assert_eq!(entries, vec!["sentinel".to_owned()], "{hostile:?}");
            scratch.close().expect("cleanup");
        }
    }

    #[test]
    fn apply_scaffold_refuses_a_file_parent_before_writing() {
        let scratch = dx_test_scratch::scratch("dx-adopt-file-parent-").unwrap();
        let root = scratch.path().to_path_buf();
        fs::write(root.join(".vscode"), "file\n").expect("blocker");
        let mut applied = Applied::default();
        let err = apply_init(&root, "demo", &mut applied).expect_err("file parent refused");
        assert_eq!(
            err,
            AdoptError::NotADirectory {
                path: ".vscode".to_owned()
            }
        );
        assert_eq!(err.to_string(), ".vscode is not a directory");
        assert_eq!(applied, Applied::default());
        let names: Vec<String> = fs::read_dir(&root)
            .expect("read")
            .map(|res| {
                res.expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec![".vscode".to_owned()]);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn init_leaves_existing_files_untouched() {
        let scratch = dx_test_scratch::scratch("dx-adopt-shared-collision-").unwrap();
        let root = scratch.path().join("root");
        fs::create_dir_all(&root).expect("root");
        fs::write(root.join(".envrc"), "mine\n").expect("handwritten");
        let init = entries(|sink| apply_init(&root, "demo", sink)).expect("init");
        assert!(init.contains(&"refused:.envrc".to_owned()), "{init:?}");
        assert!(init.contains(&".dx/pins".to_owned()), "{init:?}");
        assert_eq!(fs::read_to_string(root.join(".envrc")).unwrap(), "mine\n");
        scratch.close().expect("cleanup");
    }

    fn old_ci() -> String {
        render_consumer_caller().replace(CONSUMER_WORKFLOW_PIN, OLD_SHA)
    }

    fn refreshed(root: &Path) -> Vec<String> {
        let files = plan_init_files_full(
            "refresh",
            "main",
            &all_families(),
            &EditorTools::default(),
            CiProvider::Github,
        )
        .expect("plan");
        let mut applied = Applied::default();
        refresh_scaffold(root, &files, &mut applied).expect("refresh");
        applied.wrote
    }

    #[test]
    fn devcontainer_refresh_changes_only_the_pins() {
        let scratch = dx_test_scratch::scratch("dx-adopt-devcontainer-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(".devcontainer")).expect("dir");
        let path = root.join(".devcontainer/devcontainer.json");
        let old = DEVCONTAINER_JSON
            .replace(
                "b1e3b08610ae0b2599f57c3a492eebc93d1d26dbaefb4a0bad0caa7149e4ec95",
                &"0".repeat(64),
            )
            .replace("bazel:1.2.2", "bazel:1.0.0")
            .replace(
                "  \"mounts\"",
                "  // mine\n  \"customizations\": {\"vscode\": {}},\n  \"mounts\"",
            );
        fs::write(&path, &old).expect("write");
        refreshed(root);
        let expected = DEVCONTAINER_JSON.replace(
            "  \"mounts\"",
            "  // mine\n  \"customizations\": {\"vscode\": {}},\n  \"mounts\"",
        );
        assert_eq!(fs::read_to_string(&path).expect("read"), expected);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn devcontainer_refresh_leaves_other_images_alone() {
        let scratch = dx_test_scratch::scratch("dx-adopt-devcontainer-other-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(".devcontainer")).expect("dir");
        let path = root.join(".devcontainer/devcontainer.json");
        let mine = "{\n  \"image\": \"example.com/mine:1@sha256:abc\",\n  \"features\": {}\n}\n";
        fs::write(&path, mine).expect("write");
        refreshed(root);
        assert_eq!(fs::read_to_string(&path).expect("read"), mine);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn recommendations_gain_detected_ids_and_respect_unwanted() {
        let scratch = dx_test_scratch::scratch("dx-adopt-owned-recs-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(".vscode")).expect("dir");
        fs::write(root.join("main.go"), "package main\n").expect("go");
        fs::write(root.join("a.rs"), "").expect("rs");
        let mine = "{\n  // mine\n  \"recommendations\": [\"me.mine\", \"ms-python.python\"],\n  \"unwantedRecommendations\": [\"rust-lang.rust-analyzer\"]\n}\n";
        fs::write(root.join(".vscode/extensions.json"), mine).expect("write");
        let files = plan_init_files_at(root, "refresh", None).expect("plan");
        let mut applied = Applied::default();
        refresh_scaffold(root, &files, &mut applied).expect("refresh");
        let text = fs::read_to_string(root.join(".vscode/extensions.json")).expect("read");
        assert!(text.contains("// mine"), "{text}");
        let ids = jsonc::parse(&text).expect("json")["recommendations"].clone();
        assert_eq!(
            ids,
            json!([
                "me.mine",
                "ms-python.python",
                "bazelbuild.vscode-bazel",
                "tamasfe.even-better-toml",
                "golang.go"
            ])
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn owned_settings_keep_comments_and_user_keys() {
        let scratch = dx_test_scratch::scratch("dx-adopt-owned-json-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(".vscode")).expect("dir");
        let mine = "{\n  // mine\n  \"editor.tabSize\": 2,\n  \"go.toolsManagement.checkForUpdates\": \"on\",\n  \"search.exclude\": {\"**/mine\": true,},\n}\n";
        fs::write(root.join(".vscode/settings.json"), mine).expect("write");
        let wrote = refreshed(root);
        assert_eq!(wrote, [".vscode/settings.json"]);
        let text = fs::read_to_string(root.join(".vscode/settings.json")).expect("read");
        assert!(text.contains("// mine"), "{text}");
        assert!(text.contains("\"editor.tabSize\": 2"), "{text}");
        assert!(text.contains("\"**/mine\": true"), "{text}");
        assert!(
            text.contains("\"go.toolsManagement.checkForUpdates\": \"off\""),
            "{text}"
        );
        assert!(text.contains("clangd.path"), "{text}");
        assert!(!root.join(".github").exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn an_old_bazel_run_rust_command_is_replaced_by_the_launcher() {
        let scratch = dx_test_scratch::scratch("dx-adopt-owned-rust-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(".vscode")).expect("dir");
        let old = "{\"rust-analyzer.check.overrideCommand\": [\"bazel\", \"run\", \"@rules_rust//tools/rust_analyzer:flycheck\", \"--\", \"--saved-file\", \"$saved_file\"]}\n";
        fs::write(root.join(".vscode/settings.json"), old).expect("write");
        refreshed(root);
        let text = fs::read_to_string(root.join(".vscode/settings.json")).expect("read");
        let parsed: Value = from_str(&text).expect("json");
        assert_eq!(
            parsed["rust-analyzer.check.overrideCommand"],
            editor_settings_value(&all_families(), &EditorTools::default())["rust-analyzer.check.overrideCommand"]
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn second_apply_changes_nothing() {
        let scratch = dx_test_scratch::scratch("dx-adopt-owned-twice-").unwrap();
        let root = scratch.path();
        let first = entries(|sink| apply_init(root, "demo", sink)).expect("first");
        assert!(
            first.contains(&".vscode/settings.json".to_owned()),
            "{first:?}"
        );
        let before = fs::read(root.join(".vscode/settings.json")).expect("read");
        let ci = fs::read(root.join(".github/workflows/ci.yml")).expect("read");
        let second = entries(|sink| apply_init(root, "demo", sink)).expect("second");
        assert!(
            second.iter().all(|res| res.starts_with("refused:")),
            "{second:?}"
        );
        assert!(
            !second.contains(&"refused:.vscode/settings.json".to_owned()),
            "{second:?}"
        );
        assert_eq!(
            fs::read(root.join(".vscode/settings.json")).expect("read"),
            before
        );
        assert_eq!(
            fs::read(root.join(".github/workflows/ci.yml")).expect("read"),
            ci
        );
        let files = plan_init_files_at(root, "refresh", None).expect("plan");
        let mut applied = Applied::default();
        refresh_scaffold(root, &files, &mut applied).expect("refresh");
        assert!(applied.wrote.is_empty(), "{:?}", applied.wrote);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn pin_update_changes_exactly_one_line() {
        let scratch = dx_test_scratch::scratch("dx-adopt-owned-pin-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(".github/workflows")).expect("dir");
        let old = old_ci();
        fs::write(root.join(".github/workflows/ci.yml"), &old).expect("write");
        let wrote = refreshed(root);
        assert_eq!(wrote, [".github/workflows/ci.yml"]);
        let new = fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("read");
        let changed = old
            .lines()
            .zip(new.lines())
            .filter(|&(old_line, new_line)| old_line != new_line)
            .count();
        assert_eq!(changed, 1, "{new}");
        assert_eq!(old.lines().count(), new.lines().count());
        assert_eq!(new, render_consumer_caller());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn pin_update_repins_release_and_keeps_added_jobs() {
        let scratch = dx_test_scratch::scratch("dx-adopt-owned-release-pin-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(".github/workflows")).expect("dir");
        let release = root.join(".github/workflows/release.yml");
        let stale = "0123456789abcdef0123456789abcdef01234567";
        let old = format!(
            "{}  extra:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo hi\n",
            render_release_caller().replace(CONSUMER_WORKFLOW_PIN, stale)
        );
        fs::write(&release, &old).expect("write");
        refreshed(root);
        let new = fs::read_to_string(&release).expect("read");
        assert_eq!(new, old.replace(stale, CONSUMER_WORKFLOW_PIN));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn ci_without_the_workflow_call_is_left_untouched() {
        let scratch = dx_test_scratch::scratch("dx-adopt-owned-refused-").unwrap();
        let root = scratch.path();
        fs::create_dir_all(root.join(".github/workflows")).expect("dir");
        let mine = "name: ci\njobs: {}\n";
        fs::write(root.join(".github/workflows/ci.yml"), mine).expect("write");
        let _unused: Vec<String> = entries(|sink| apply_init(root, "demo", sink)).expect("init");
        assert_eq!(
            fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("read"),
            mine
        );
        scratch.close().expect("cleanup");
    }
}
