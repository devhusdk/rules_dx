use alloc::collections::BTreeMap;
use std::path::Path;

use dx_adopt::StatusCheck;
use dx_path::state::LOCAL_DIR;
use dx_setup::{CURRENT_LINK_NAME, CommitError, ENVIRONMENTS_DIR_NAME, SETUPS_DIR_NAME};

use crate::exec::{ENV_ARTIFACTS_DIR, ENV_VALUES_FILE};
use dx_path::{host::Os, state};
use std::fs;

const REFRESH: &str = "dx sync";

fn tools(status: &str, detail: String, hint: &str) -> StatusCheck {
    StatusCheck {
        detail,
        hint: hint.to_owned(),
        name: "tools".to_owned(),
        status: status.to_owned(),
    }
}

fn relative(text: &str, workspace: &Path) -> String {
    let prefix = format!("{}{}", workspace.display(), std::path::MAIN_SEPARATOR);
    text.replace(&prefix, "")
}

fn selection_error(error: &CommitError, workspace: &Path) -> StatusCheck {
    tools(
        "error",
        format!("unavailable: {}", relative(&error.to_string(), workspace)),
        &format!("remove {LOCAL_DIR}/{SETUPS_DIR_NAME}/{CURRENT_LINK_NAME}, then run {REFRESH}"),
    )
}

fn leaf_problem(leaf: &Path, key: &str, os: Os) -> Option<String> {
    match fs::symlink_metadata(leaf) {
        Err(_) => Some(format!("{key} is missing")),
        Ok(meta) if meta.file_type().is_symlink() => fs::metadata(leaf)
            .is_err()
            .then(|| format!("{key} points at a missing Bazel artifact")),
        Ok(meta) if os == Os::Windows && meta.is_file() => None,
        Ok(_) => Some(format!("{key} is not a managed link")),
    }
}

pub(crate) fn managed_tools_check(workspace: &Path) -> StatusCheck {
    let pair = match dx_setup::read_current_pair(workspace) {
        Ok(Some(pair)) => pair,
        Ok(None) => {
            return tools(
                "warn",
                format!(
                    "unknown: no managed environment is selected in {LOCAL_DIR}/{SETUPS_DIR_NAME}/{CURRENT_LINK_NAME}"
                ),
                REFRESH,
            );
        }
        Err(error) => return selection_error(&error, workspace),
    };
    let id = pair.environment.as_str();
    let short = id.get(..12).unwrap_or(id);
    let dir = state::local_dir(workspace)
        .join(ENVIRONMENTS_DIR_NAME)
        .join(id);
    if !dir.is_dir() {
        return tools(
            "error",
            format!(
                "unavailable: selected environment {short} is missing from {LOCAL_DIR}/{ENVIRONMENTS_DIR_NAME}"
            ),
            REFRESH,
        );
    }
    let Ok(values) = fs::read_to_string(dir.join(ENV_VALUES_FILE)) else {
        return tools(
            "error",
            format!("unavailable: environment {short} has no readable {ENV_VALUES_FILE}"),
            REFRESH,
        );
    };
    let keys: BTreeMap<String, String> = match serde_json::from_str(&values) {
        Ok(keys) => keys,
        Err(error) => {
            return tools(
                "error",
                format!(
                    "unavailable: environment {short} has a corrupt {ENV_VALUES_FILE}: {error}"
                ),
                REFRESH,
            );
        }
    };
    if keys.is_empty() {
        return tools(
            "ok",
            format!("not applicable: environment {short} declares no managed tools"),
            "dx sync",
        );
    }
    let artifacts = dir.join(ENV_ARTIFACTS_DIR);
    let problems: Vec<String> = keys
        .keys()
        .filter_map(|key| leaf_problem(&artifacts.join(key), key, Os::host()))
        .collect();
    if !problems.is_empty() {
        return tools(
            "error",
            format!("unavailable: environment {short}: {}", problems.join("; ")),
            REFRESH,
        );
    }
    let noun = if keys.len() == 1 { "tool" } else { "tools" };
    tools(
        "ok",
        format!(
            "available: {} managed {noun} in environment {short}",
            keys.len()
        ),
        "dx sync",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_os_sys_core::fs::{link_dir, link_file};
    use std::path::PathBuf;

    const ENV: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const GEN: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const SETUP: &str = "3b047baa3764c0439825877a47aabce13030571807c14b34ba597ca402021770";

    fn select(root: &Path) -> PathBuf {
        let env = root.join(".dx/local/environments").join(ENV);
        fs::create_dir_all(env.join("artifacts")).expect("env");
        fs::create_dir_all(root.join(".dx/local/generated").join(GEN)).expect("gen");
        let record = root.join(".dx/local/setups").join(SETUP);
        fs::create_dir_all(&record).expect("record");
        link_dir(
            Path::new(&format!("../../environments/{ENV}/")),
            &record.join("environment"),
        )
        .expect("symlink");
        link_dir(
            Path::new(&format!("../../generated/{GEN}/")),
            &record.join("generated"),
        )
        .expect("symlink");
        link_dir(Path::new(SETUP), &root.join(".dx/local/setups/current")).expect("symlink");
        env
    }

    fn install(env: &Path, root: &Path, key: &str) {
        let artifact = root.join(format!("bazel-out-{key}"));
        fs::write(&artifact, "#!/bin/sh\n").expect("artifact");
        link_file(&artifact, &env.join("artifacts").join(key)).expect("link");
    }

    #[test]
    fn unselected_environment_is_unknown() {
        let scratch = dx_test_scratch::tempdir("dx-status-tools-none-");
        let check = managed_tools_check(scratch.path());
        assert_eq!(check.status, "warn");
        assert!(check.detail.starts_with("unknown:"), "{}", check.detail);
        assert_eq!(check.hint, "dx sync");
    }

    #[test]
    fn selected_tools_are_available() {
        let scratch = dx_test_scratch::tempdir("dx-status-tools-ok-");
        let root = scratch.path();
        let env = select(root);
        install(&env, root, "tool");
        fs::write(env.join("values.json"), r#"{"tool":"v"}"#).expect("values");
        let check = managed_tools_check(root);
        assert_eq!(check.status, "ok", "{}", check.detail);
        assert_eq!(
            check.detail,
            "available: 1 managed tool in environment aaaaaaaaaaaa"
        );
        fs::write(env.join("values.json"), "{}").expect("values");
        let empty = managed_tools_check(root);
        assert_eq!(empty.status, "ok");
        assert!(
            empty.detail.starts_with("not applicable:"),
            "{}",
            empty.detail
        );
    }

    #[test]
    fn a_leaf_is_what_the_host_creates_for_it() {
        let scratch = dx_test_scratch::tempdir("dx-status-tools-leaf-");
        let file = scratch.path().join("file");
        let tree = scratch.path().join("tree");
        let dangling = scratch.path().join("dangling");
        fs::write(&file, "tool").expect("file");
        fs::create_dir_all(&tree).expect("tree");
        link_dir(&scratch.path().join("gone"), &dangling).expect("dangling");
        let foreign = Some("k is not a managed link".to_owned());
        assert_eq!(leaf_problem(&file, "k", Os::Windows), None);
        assert_eq!(leaf_problem(&file, "k", Os::Linux), foreign);
        for os in [Os::Windows, Os::Linux] {
            assert_eq!(leaf_problem(&tree, "k", os), foreign);
            assert_eq!(
                leaf_problem(&dangling, "k", os),
                Some("k points at a missing Bazel artifact".to_owned())
            );
            assert_eq!(
                leaf_problem(&scratch.path().join("absent"), "k", os),
                Some("k is missing".to_owned())
            );
        }
    }

    #[test]
    fn missing_and_corrupt_tools_fail() {
        let scratch = dx_test_scratch::tempdir("dx-status-tools-bad-");
        let root = scratch.path();
        let env = select(root);
        link_dir(&root.join("bazel-out-gone"), &env.join("artifacts/gone")).expect("dangling");
        fs::create_dir_all(env.join("artifacts/plain")).expect("plain");
        fs::write(
            env.join("values.json"),
            r#"{"absent":"v","gone":"v","plain":"v"}"#,
        )
        .expect("values");
        let check = managed_tools_check(root);
        assert_eq!(check.status, "error");
        assert_eq!(
            check.detail,
            "unavailable: environment aaaaaaaaaaaa: absent is missing; gone points at a missing Bazel artifact; plain is not a managed link"
        );
        assert_eq!(check.hint, "dx sync");
        fs::write(env.join("values.json"), "not json").expect("values");
        let corrupt = managed_tools_check(root);
        assert_eq!(corrupt.status, "error");
        assert!(
            corrupt.detail.contains("corrupt values.json"),
            "{}",
            corrupt.detail
        );
        fs::remove_file(env.join("values.json")).expect("rm values");
        assert!(
            managed_tools_check(root)
                .detail
                .contains("no readable values.json")
        );
        fs::remove_dir_all(&env).expect("rm env");
        let pruned = managed_tools_check(root);
        assert_eq!(pruned.status, "error");
        assert!(
            pruned
                .detail
                .contains("is missing from .dx/local/environments"),
            "{}",
            pruned.detail
        );
    }

    #[test]
    fn foreign_selection_fails_without_absolute_paths() {
        let scratch = dx_test_scratch::tempdir("dx-status-tools-foreign-");
        let root = scratch.path();
        fs::create_dir_all(root.join(".dx/local/setups/current")).expect("foreign dir");
        let check = managed_tools_check(root);
        assert_eq!(check.status, "error");
        assert!(check.detail.starts_with("unavailable:"), "{}", check.detail);
        assert!(
            !check.detail.contains(&root.display().to_string()),
            "{}",
            check.detail
        );
        assert_eq!(
            check.hint,
            "remove .dx/local/setups/current, then run dx sync"
        );
    }
}
