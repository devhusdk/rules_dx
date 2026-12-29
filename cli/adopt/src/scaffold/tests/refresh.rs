use super::{OLD_SHA, OLD_SHA_FOR_GITLAB, all_families, apply_init};
use crate::scaffold::Applied;
use crate::scaffold::FileKind;
use crate::scaffold::ScaffoldFile;
use crate::scaffold::apply::owned_file_drift;
use crate::scaffold::apply::refresh_scaffold;
use crate::scaffold::editor::EditorTools;
use crate::scaffold::entries;
use crate::scaffold::merge::merge_owned;
use crate::scaffold::plan::devcontainer_json;
use crate::scaffold::plan::plan_init_files_full;
use crate::scaffold::plan::{Deployments, plan_init_files_at};
use crate::scaffold::workflow::CONSUMER_WORKFLOW_PIN;
use crate::scaffold::workflow::CiProvider;
use crate::scaffold::workflow::render_consumer_caller;
use crate::scaffold::workflow::render_gitlab_caller;
use crate::scaffold::workflow::render_release_caller;
use dx_module_bazel::RULES_DX;
use std::fs;
use std::path::Path;

#[test]
fn owned_file_drift_reports_an_unreadable_file() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-drift-");
    let root = scratch.path();
    let file = ScaffoldFile {
        content: "{}\n".to_owned(),
        kind: FileKind::DevcontainerPins,
        path: ".devcontainer/devcontainer.json".to_owned(),
    };
    assert_eq!(owned_file_drift(root, &file), Ok(false));
    fs::create_dir_all(root.join(".devcontainer")).expect("dir");
    fs::write(root.join(&file.path), b"\xff\xfe").expect("bytes");
    let error = owned_file_drift(root, &file).expect_err("not UTF-8");
    assert!(
        error.message().contains(".devcontainer/devcontainer.json"),
        "{error:?}"
    );
    scratch.close().expect("cleanup");
}

#[test]
fn a_gitlab_pin_moves_only_the_commit() {
    let old = render_gitlab_caller(RULES_DX).replace(CONSUMER_WORKFLOW_PIN, OLD_SHA_FOR_GITLAB);
    let merged =
        merge_owned(FileKind::GitlabPin, &old, &render_gitlab_caller(RULES_DX)).expect("merge");
    assert_eq!(merged, render_gitlab_caller(RULES_DX));
}

fn old_ci() -> String {
    render_consumer_caller().replace(CONSUMER_WORKFLOW_PIN, OLD_SHA)
}

fn refreshed(root: &Path) -> Vec<String> {
    let files = plan_init_files_full(
        "refresh",
        RULES_DX,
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
    let old = devcontainer_json(RULES_DX)
        .replace(
            "b1e3b08610ae0b2599f57c3a492eebc93d1d26dbaefb4a0bad0caa7149e4ec95",
            &"0".repeat(64),
        )
        .replace("bazel:1.2.2", "bazel:1.0.0")
        .replace(
            "\t\"mounts\"",
            "\t// mine\n\t\"customizations\": {\"vscode\": {}},\n\t\"mounts\"",
        );
    fs::write(&path, &old).expect("write");
    drop(refreshed(root));
    let expected = devcontainer_json(RULES_DX).replace(
        "\t\"mounts\"",
        "\t// mine\n\t\"customizations\": {\"vscode\": {}},\n\t\"mounts\"",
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
fn existing_vscode_files_are_never_rewritten() {
    let scratch = dx_test_scratch::tempdir("dx-adopt-owned-vscode-");
    let root = scratch.path();
    fs::create_dir_all(root.join(".vscode")).expect("dir");
    fs::write(root.join("main.go"), "package main\n").expect("go");
    let mine = [
        (
            ".vscode/settings.json",
            "{\n  // mine\n  \"go.toolsManagement.checkForUpdates\": \"on\",\n}\n",
        ),
        (
            ".vscode/extensions.json",
            "{\n  // mine\n  \"recommendations\": [\"me.mine\"]\n}\n",
        ),
    ];
    for (path, text) in mine {
        fs::write(root.join(path), text).expect("write");
    }
    assert_eq!(refreshed(root), Vec::<String>::new());
    let init = entries(|sink| apply_init(root, "demo", sink)).expect("init");
    for (path, text) in mine {
        assert!(init.contains(&format!("refused:{path}")), "{init:?}");
        assert_eq!(fs::read_to_string(root.join(path)).expect("read"), text);
    }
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
        second.contains(&"refused:.vscode/settings.json".to_owned()),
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
    let files = plan_init_files_at(root, "refresh", None, Deployments::InBuildFiles).expect("plan");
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
        render_release_caller(RULES_DX).replace(CONSUMER_WORKFLOW_PIN, stale)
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

#[test]
fn init_pins_the_dx_bazel_and_keeps_another_bazel() {
    let preset = format!("{}\n", dx_preset::PRESET_BAZEL_PIN);
    let older = preset.replace(dx_preset::PRESET_BAZEL_VERSION, "0.0.1");
    let release = |suffix: &str| {
        let (base, _) = dx_preset::PRESET_BAZEL_PIN
            .split_once("-dx")
            .expect("a dx release");
        format!("{base}{suffix}\n")
    };
    for (before, after) in [
        (None, preset.clone()),
        (Some(String::new()), preset.clone()),
        (Some(older.clone()), preset.clone()),
        (
            Some(older.replace('\n', "\r\n")),
            preset.replace('\n', "\r\n"),
        ),
        (Some(release("-dx0")), preset.clone()),
        (
            Some(older.replace("0.0.1-dx", "0.0.1-rc4dx")),
            preset.clone(),
        ),
        (Some(release("-dx1000")), release("-dx1000")),
        (Some(release("-custom")), release("-custom")),
        (Some("8.4.0\n".to_owned()), "8.4.0\n".to_owned()),
        (Some("me/8.4.0\n".to_owned()), "me/8.4.0\n".to_owned()),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-adopt-bazel-pin-");
        let root = scratch.path();
        let path = root.join(".bazelversion");
        if let Some(text) = &before {
            fs::write(&path, text).expect("write");
        }
        let changes = before.as_ref() != Some(&after);
        for expected in [changes, false] {
            let wrote = entries(|sink| apply_init(root, "demo", sink)).expect("init");
            assert_eq!(
                wrote.contains(&".bazelversion".to_owned()),
                expected,
                "{before:?}: {wrote:?}"
            );
            assert_eq!(fs::read_to_string(&path).expect("read"), after);
        }
        scratch.close().expect("cleanup");
    }
}
