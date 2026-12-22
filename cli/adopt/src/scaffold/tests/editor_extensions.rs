use super::all_families;
use crate::scaffold::editor::EditorTools;
use crate::scaffold::editor::GOPLS;
use crate::scaffold::editor::editor_settings_value;
use crate::scaffold::plan::plan_init_files_at;
use crate::scaffold::plan::plan_init_files_full;
use crate::scaffold::workflow::CiProvider;
use serde_json::{Value, from_str, json};
use std::fs;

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
        Value::from("${workspaceFolder}/.cache/dx/bin/clangd")
    );
    assert_eq!(
        parsed["clangd.arguments"],
        json!(["--compile-commands-dir=${workspaceFolder}/.cache/dx/ide/cc"])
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
    let scratch = dx_test_scratch::tempdir("dx-adopt-editor-recs-");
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
fn extensions_read_the_config_dx_check_reads() {
    let mut files = all_families();
    let _: bool = files.insert(".sh".to_owned());
    let base = editor_settings_value(&files, &EditorTools::default());
    assert_eq!(
        base["ruff.configuration"],
        "${workspaceFolder}/.cache/dx/config/ruff/base.toml"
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
