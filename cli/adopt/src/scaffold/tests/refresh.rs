use super::{OLD_SHA, OLD_SHA_FOR_GITLAB, all_families, apply_init, tree};
use crate::scaffold::Applied;
use crate::scaffold::FileKind;
use crate::scaffold::ScaffoldFile;
use crate::scaffold::apply::owned_file_drift;
use crate::scaffold::apply::refresh_scaffold;
use crate::scaffold::editor::EditorTools;
use crate::scaffold::editor::editor_settings_value;
use crate::scaffold::editor::render_editor_recommendations;
use crate::scaffold::entries;
use crate::scaffold::merge::merge_owned;
use crate::scaffold::plan::DEVCONTAINER_JSON;
use crate::scaffold::plan::plan_init_files_at;
use crate::scaffold::plan::plan_init_files_full;
use crate::scaffold::workflow::CONSUMER_WORKFLOW_PIN;
use crate::scaffold::workflow::CiProvider;
use crate::scaffold::workflow::render_consumer_caller;
use crate::scaffold::workflow::render_gitlab_caller;
use crate::scaffold::workflow::render_release_caller;
use dx_merge::jsonc;
use serde_json::{Value, from_str, json};
use std::fs;
use std::path::Path;

#[test]
fn owned_file_drift_reports_an_unreadable_file() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-drift-");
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
    let merged = merge_owned(FileKind::GitlabPin, &old, &render_gitlab_caller()).expect("merge");
    assert_eq!(merged, render_gitlab_caller());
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
    let scratch = dx_test_scratch::tempdir("dx-adopt-devcontainer-");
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
    drop(refreshed(root));
    let expected = DEVCONTAINER_JSON.replace(
        "  \"mounts\"",
        "  // mine\n  \"customizations\": {\"vscode\": {}},\n  \"mounts\"",
    );
    assert_eq!(fs::read_to_string(&path).expect("read"), expected);
    scratch.close().expect("cleanup");
}

#[test]
fn devcontainer_refresh_leaves_other_images_alone() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-devcontainer-other-");
    let root = scratch.path();
    fs::create_dir_all(root.join(".devcontainer")).expect("dir");
    let path = root.join(".devcontainer/devcontainer.json");
    let mine = "{\n  \"image\": \"example.com/mine:1@sha256:abc\",\n  \"features\": {}\n}\n";
    fs::write(&path, mine).expect("write");
    drop(refreshed(root));
    assert_eq!(fs::read_to_string(&path).expect("read"), mine);
    scratch.close().expect("cleanup");
}

#[test]
fn recommendations_gain_detected_ids_and_respect_unwanted() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-owned-recs-");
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
    let scratch = dx_test_scratch::tempdir("dx-adopt-owned-json-");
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
    let scratch = dx_test_scratch::tempdir("dx-adopt-owned-rust-");
    let root = scratch.path();
    fs::create_dir_all(root.join(".vscode")).expect("dir");
    let old = "{\"rust-analyzer.check.overrideCommand\": [\"bazel\", \"run\", \"@rules_rust//tools/rust_analyzer:flycheck\", \"--\", \"--saved-file\", \"$saved_file\"]}\n";
    fs::write(root.join(".vscode/settings.json"), old).expect("write");
    drop(refreshed(root));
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
    let scratch = dx_test_scratch::tempdir("dx-adopt-owned-twice-");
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
    let scratch = dx_test_scratch::tempdir("dx-adopt-owned-pin-");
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
    let scratch = dx_test_scratch::tempdir("dx-adopt-owned-release-pin-");
    let root = scratch.path();
    fs::create_dir_all(root.join(".github/workflows")).expect("dir");
    let release = root.join(".github/workflows/release.yml");
    let stale = "0123456789abcdef0123456789abcdef01234567";
    let old = format!(
        "{}  extra:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo hi\n",
        render_release_caller().replace(CONSUMER_WORKFLOW_PIN, stale)
    );
    fs::write(&release, &old).expect("write");
    drop(refreshed(root));
    let new = fs::read_to_string(&release).expect("read");
    assert_eq!(new, old.replace(stale, CONSUMER_WORKFLOW_PIN));
    scratch.close().expect("cleanup");
}

#[test]
fn ci_without_the_workflow_call_is_left_untouched() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-owned-refused-");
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
