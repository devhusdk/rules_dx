use super::{all_families, tree};
use crate::DX_VERSION;
use crate::SourceTree;
use crate::scaffold::FileKind;
use crate::scaffold::editor::EditorTools;
use crate::scaffold::editor::editor_settings_value;
use crate::scaffold::editor::render_editor_recommendations;
use crate::scaffold::editor::render_editor_settings;
use crate::scaffold::merge::merge_owned;
use crate::scaffold::plan::plan_init_files;
use crate::scaffold::plan::plan_init_files_at;
use alloc::collections::BTreeSet;
use serde_json::{Value, from_str, json};
use std::fs;

#[test]
fn editor_settings_are_pretty_and_only_for_the_repo_families() {
    let java: BTreeSet<String> = [".java".to_owned()].into();
    let text = render_editor_settings(&java, &EditorTools::default());
    let value: Value = from_str(&text).expect("json");
    assert_eq!(
        text,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&value).expect("pretty")
        )
    );
    assert_eq!(
        value,
        json!({
            "evenBetterToml.schema.associations": {"/dx\\.toml$": schema_url()},
            "files.watcherExclude": {"**/.dx/local/ide/**": true, "**/bazel-*/**": true},
            "java.configuration.updateBuildConfiguration": "manual",
            "java.jdt.ls.java.home": "${workspaceFolder}/.dx/local/ide/jdk/home",
            "search.exclude": {"**/.dx/local/ide/**": true, "**/bazel-*/**": true},
        })
    );
}

#[test]
fn go_files_get_the_gopls_view() {
    let go: BTreeSet<String> = [".go".to_owned()].into();
    let settings: Value =
        from_str(&render_editor_settings(&go, &EditorTools::default())).expect("json");
    assert_eq!(settings["ui.diagnostic.staticcheck"], false);
    assert_eq!(settings["ui.diagnostic.analyses"]["shadow"], true);
    assert!(settings.get("go.vetFlags").is_none());
    let none: Value = from_str(&render_editor_settings(
        &BTreeSet::new(),
        &EditorTools::default(),
    ))
    .expect("json");
    assert_eq!(
        none,
        json!({
            "evenBetterToml.schema.associations": {"/dx\\.toml$": schema_url()},
            "files.watcherExclude": {"**/.dx/local/ide/**": true, "**/bazel-*/**": true},
            "search.exclude": {"**/.dx/local/ide/**": true, "**/bazel-*/**": true},
        })
    );
}

#[test]
fn broken_dx_toml_is_an_error() {
    let root = dx_test_scratch::tempdir("broken-dx-toml");
    fs::write(root.path().join("dx.toml"), "skip_tools = [").expect("write");
    let error = EditorTools::detect(&SourceTree::changing(root.path())).expect_err("broken");
    let plan_error = plan_init_files_at(root.path(), "demo", None).expect_err("broken");
    let expected = "dx.toml:1:15: invalid TOML: unclosed array, expected `]`";
    assert_eq!(
        [error.to_string(), plan_error.to_string()],
        [expected, expected]
    );
}

#[test]
fn ruff_configuration_follows_the_root_file() {
    let root = dx_test_scratch::tempdir("ruff-config");
    fs::write(root.path().join("app.py"), "").expect("write");
    let none = EditorTools::detect(&SourceTree::changing(root.path())).expect("detect");
    assert_eq!(none.ruff_config, "");
    let py: BTreeSet<String> = [".py".to_owned()].into();
    let settings: Value = from_str(&render_editor_settings(&py, &none)).expect("json");
    assert_eq!(
        settings["ruff.configuration"],
        "${workspaceFolder}/.dx/local/config/ruff/base.toml"
    );
    fs::write(root.path().join("ruff.toml"), "").expect("write");
    let tools = EditorTools::detect(&SourceTree::changing(root.path())).expect("detect");
    assert_eq!(tools.ruff_config, "ruff.toml");
    let settings_with: Value = from_str(&render_editor_settings(&py, &tools)).expect("json");
    assert_eq!(
        settings_with["ruff.configuration"],
        "${workspaceFolder}/ruff.toml"
    );
}

fn settings_of(extensions: &[&str], tools: &EditorTools) -> Value {
    from_str(&render_editor_settings(&tree(extensions), tools)).expect("json")
}

#[test]
fn eslint_stylelint_and_biome_follow_root_files_or_the_base() {
    let base = settings_of(&[".ts", ".css"], &EditorTools::default());
    assert_eq!(
        base["eslint.options"]["overrideConfigFile"],
        "${workspaceFolder}/.dx/local/config/eslint/base.mjs"
    );
    assert_eq!(
        base["stylelint.configFile"],
        "${workspaceFolder}/.dx/local/config/stylelint/base.json"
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
    let after_keys: Vec<String> = from_str::<serde_json::Map<String, Value>>(&after)
        .expect("json")
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        after_keys,
        [
            "evenBetterToml.schema.associations",
            "files.watcherExclude",
            "python.analysis.extraPaths",
            "python.defaultInterpreterPath",
            "ruff.configuration",
            "ruff.path",
            "search.exclude",
            "typescript.tsdk",
        ]
    );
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
    let recs_all = render_editor_recommendations(&files, &all);
    assert_eq!(
        [
            from_str::<Value>(&recs).expect("json"),
            from_str::<Value>(&recs_all).expect("json")
        ],
        [
            json!({"recommendations": [
                "bazelbuild.vscode-bazel",
                "tamasfe.even-better-toml",
                "ms-python.python",
                "bradlc.vscode-tailwindcss",
                "charliermarsh.ruff",
            ]}),
            json!({"recommendations": [
                "bazelbuild.vscode-bazel",
                "tamasfe.even-better-toml",
                "ms-python.python",
                "bradlc.vscode-tailwindcss",
                "charliermarsh.ruff",
                "dbaeumer.vscode-eslint",
                "biomejs.biome",
                "stylelint.vscode-stylelint",
            ]}),
        ]
    );
}

#[test]
fn editor_files_point_dx_toml_at_the_pinned_schema() {
    let files = tree(&[".rs"]);
    let recs: Value = from_str(&render_editor_recommendations(
        &files,
        &EditorTools::default(),
    ))
    .expect("json");
    assert_eq!(
        recs,
        json!({"recommendations": [
            "bazelbuild.vscode-bazel",
            "tamasfe.even-better-toml",
            "rust-lang.rust-analyzer",
        ]})
    );
    let settings = render_editor_settings(&files, &EditorTools::default());
    let parsed: Value = from_str(&settings).expect("json");
    let url = parsed["evenBetterToml.schema.associations"]["/dx\\.toml$"]
        .as_str()
        .expect("url");
    assert_eq!(url, schema_url());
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
    assert_eq!(
        settings,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&parsed).expect("pretty")
        )
    );
    let keys: BTreeSet<&str> = parsed
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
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
        assert!(keys.contains(key), "lost {key}");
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
        format!(
            "${{workspaceFolder}}/.dx/local/ide/{}/{}",
            dx_ide::RUST_ANALYZER_DIR,
            dx_ide::DISCOVER_FILE
        ),
        "--bazel_startup_option=--output_base=${workspaceFolder}/.dx/local/ide/rust",
        "{arg}"
    ]);
    let check_argv = json!([
        format!(
            "${{workspaceFolder}}/.dx/local/ide/{}/{}",
            dx_ide::RUST_ANALYZER_DIR,
            dx_ide::FLYCHECK_FILE
        ),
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

fn schema_url() -> String {
    format!("https://github.com/devhusdk/rules_dx/releases/download/v{DX_VERSION}/dx.schema.json")
}
