use crate::AdoptError;
use crate::DX_VERSION;
use crate::SourceTree;
use alloc::collections::BTreeSet;
use dx_generate::base_path;
use dx_generate::tools_gen::TOOL_CONFIGS;
use serde_json::{Value, from_str, json, to_string_pretty};

pub(crate) const IDE_OUTPUT_BASE: &str = ".dx/local/ide/rust";

pub(crate) const IDE_CHECK_OUTPUT_BASE: &str = ".dx/local/ide/rust_check";

const BAZEL_EDITOR_EXTENSION: &str = "bazelbuild.vscode-bazel";

pub(super) const LANGUAGE_EDITOR_EXTENSIONS: [(&str, &[&str]); 17] = [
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

pub(super) const TOOL_EDITOR_EXTENSIONS: [(&str, &str, &[&str]); 4] = [
    ("ruff", "charliermarsh.ruff", &[".py", ".pyi"]),
    ("eslint", "dbaeumer.vscode-eslint", JS_FILES),
    ("biome", "biomejs.biome", JS_FILES),
    ("stylelint", "stylelint.vscode-stylelint", CSS_FILES),
];

const TOML_EDITOR_EXTENSION: &str = "tamasfe.even-better-toml";

pub(super) const TOML_ASSOCIATIONS_KEY: &str = "evenBetterToml.schema.associations";

const DX_TOML_PATTERN: &str = "/dx\\.toml$";

pub(super) const GOPLS: &str = include_str!("../../../../core/quality/configs/gopls/gopls.json");

#[derive(Clone, Debug, Default)]
pub(crate) struct EditorTools {
    pub(crate) biome_config: String,
    pub(crate) eslint_config: String,
    pub(crate) ruff_config: String,
    pub(crate) selected: Option<BTreeSet<String>>,
    pub(crate) stylelint_config: String,
}

impl EditorTools {
    #[inline]
    pub(crate) fn detect(tree: &SourceTree) -> Result<Self, AdoptError> {
        let root = tree.root();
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
            dx_generate::selected_configs(config.as_ref(), &crate::detected_families(tree))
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

fn dx_toml_schema_url() -> String {
    format!("https://github.com/devhusdk/rules_dx/releases/download/v{DX_VERSION}/dx.schema.json")
}

pub(super) fn render_editor_recommendations(
    extensions: &BTreeSet<String>,
    tools: &EditorTools,
) -> String {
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

fn rust_analyzer_settings(ide: &str, base: &str) -> Value {
    json!({
        "rust-analyzer.workspace.discoverConfig": {
            "command": [
                format!("{ide}/{}/{}", dx_ide::RUST_ANALYZER_DIR, dx_ide::DISCOVER_FILE),
                format!("--bazel_startup_option={base}"),
                "{arg}",
            ],
            "progressLabel": "rules_rust",
            "filesToWatch": ["BUILD", "BUILD.bazel", "MODULE.bazel", "WORKSPACE", "WORKSPACE.bazel"],
        },
        "rust-analyzer.check.overrideCommand": [
            format!("{ide}/{}/{}", dx_ide::RUST_ANALYZER_DIR, dx_ide::FLYCHECK_FILE),
            format!("--output-base=${{workspaceFolder}}/{IDE_CHECK_OUTPUT_BASE}"),
            "--saved-file",
            "$saved_file",
        ],
    })
}

pub(super) fn editor_settings_value(extensions: &BTreeSet<String>, tools: &EditorTools) -> Value {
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
        && let (Some(target), Value::Object(table)) = (settings.as_object_mut(), entries)
    {
        target.extend(table);
    }
}

fn add_language_settings(settings: &mut Value, extensions: &BTreeSet<String>, tools: &EditorTools) {
    let base = format!("--output_base=${{workspaceFolder}}/{IDE_OUTPUT_BASE}");
    let ide = format!("${{workspaceFolder}}/{}", dx_ide::IDE_DIR);
    let bin = |name: &str| format!("${{workspaceFolder}}/{LOCAL_BIN}/{name}");
    let config = |id: &str, root: &str| {
        let file = if root.is_empty() {
            TOOL_CONFIGS
                .iter()
                .find(|tool| tool.id == id)
                .and_then(base_path)
                .unwrap_or_default()
        } else {
            root.to_owned()
        };
        format!("${{workspaceFolder}}/{file}")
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
            config("ruff", &tools.ruff_config).into(),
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
                "overrideConfigFile": config("eslint", &tools.eslint_config),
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
                config("biome", &tools.biome_config).into(),
            ));
        }
    }
    add(JS_FILES, js);
    if tools.is_selected("stylelint") {
        add(
            CSS_FILES,
            json!({
                "stylelint.configFile": config("stylelint", &tools.stylelint_config),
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
