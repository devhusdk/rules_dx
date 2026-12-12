extern crate alloc;

use alloc::collections::BTreeMap;
use core::time::Duration;
use dx_testing::serde_json;
use std::fs;
use std::path::Path;

const PENDING: &str = "tools/testing/consumer/pending.txt";

const STORED_MODULE: &str = "consumer.MODULE.bazel";

const WORKSPACE: &str = "consumer";

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn written(rel: &str) -> bool {
    rel == STORED_MODULE || base(rel) == "BUILD.bazel"
}

fn workspace_path(rel: &str) -> &str {
    if rel == STORED_MODULE {
        "MODULE.bazel"
    } else {
        rel
    }
}

fn fixture(lang: &str) -> Result<BTreeMap<String, String>, String> {
    let snapshot = dx_testing::rlocation(dx_testing::env_text("DX_CONSUMER_JSON").trim())
        .map_err(|error| format!("DX_CONSUMER_JSON: {error}"))?;
    let files: BTreeMap<String, String> = serde_json::from_str(&dx_testing::read(&snapshot))
        .map_err(|error| format!("{}: {error}", snapshot.display()))?;
    let prefix = format!("{lang}/tests/consumer/");
    Ok(files
        .into_iter()
        .filter_map(|(path, text)| Some((path.strip_prefix(&prefix)?.to_owned(), text)))
        .collect())
}

fn workspace(files: &BTreeMap<String, String>) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir(WORKSPACE);
    let root = scratch.path().join(WORKSPACE);
    for (rel, text) in files {
        if !written(rel) {
            dx_testing::write(&root.join(rel), text);
        }
    }
    scratch
}

fn accepted_ids(files: &BTreeMap<String, String>) -> Vec<String> {
    let module = files.get(STORED_MODULE).map_or("", String::as_str);
    module
        .split(".accept(ids = [")
        .skip(1)
        .filter_map(|tail| tail.split_once(']').map(|(ids, _)| ids))
        .flat_map(|ids| ids.split('"').skip(1).step_by(2))
        .map(str::to_owned)
        .collect()
}

fn init(root: &Path, licenses: &[String]) -> Result<dx_testing::Run, String> {
    let home_dir = root.with_file_name("home");
    fs::create_dir_all(&home_dir).map_err(|error| format!("{}: {error}", home_dir.display()))?;
    let home = dx_testing::path_text(&home_dir);
    let dx = dx_testing::dx_binary();
    let bin_dir = root.with_file_name("bin");
    drop(dx_testing::fake_generate_bazel_path(
        &bin_dir,
        &dx_testing::env_file("DX_FAKE_GENERATE"),
    ));
    let bin = dx_testing::path_text(&bin_dir);
    let gazelle_bin = dx_testing::resolve_runfiles(&dx_testing::env_text("DX_GAZELLE_BIN"));
    let gazelle = dx_testing::path_text(&gazelle_bin);
    let gazelle_args = dx_testing::env_text("DX_FAKE_GAZELLE_ARGS");
    let envs = [
        ("DX_FAKE_GAZELLE", gazelle.as_str()),
        ("DX_FAKE_GAZELLE_ARGS", gazelle_args.as_str()),
        ("PATH", bin.as_str()),
        ("HOME", home.as_str()),
        ("USERPROFILE", home.as_str()),
    ];
    let mut command = dx_testing::command_for(&dx, &envs)
        .map_err(|error| format!("{}: {error}", dx.display()))?;
    let _unused = command
        .current_dir(root)
        .args(["init", "--apply", "--workspace"])
        .arg(root);
    for id in licenses {
        let _accepted = command.args(["--accept-license", id]);
    }
    dx_testing::run_command(&mut command, Duration::from_secs(60))
        .map_err(|error| format!("dx init --apply: {error}"))
}

fn differences(files: &BTreeMap<String, String>, root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for (rel, want) in files {
        let path = root.join(workspace_path(rel));
        match fs::read_to_string(&path) {
            Ok(have) if have == *want => {}
            Ok(have) => out.push(format!(
                "{rel}: differs\n--- checked in\n{want}--- written\n{have}"
            )),
            Err(error) => out.push(format!("{rel}: not written: {error}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "conformance case"]
    fn conformance_case() {
        let lang = dx_testing::env_text("DX_CONSUMER_LANG");
        let files = fixture(&lang).expect("consumer fixture");
        for required in ["BUILD.bazel", STORED_MODULE] {
            assert!(
                files.contains_key(required),
                "{lang}/tests/consumer/{required} is missing"
            );
        }
        assert!(
            files.keys().any(|rel| !written(rel)),
            "{lang}/tests/consumer holds no source file"
        );
        let scratch = workspace(&files);
        let root = scratch.path().join(WORKSPACE);
        let run = init(&root, &accepted_ids(&files)).expect("consumer init");
        let line = format!("init {lang}");
        let pending = dx_testing::read(&dx_testing::env_file("DX_CONSUMER_PENDING"))
            .lines()
            .any(|entry| entry == line);
        assert!(
            pending || run.status.success(),
            "dx init --apply failed in a copy of {lang}/tests/consumer\n{}",
            run.combined()
        );
        let differences = differences(&files, &root);
        if pending {
            assert!(
                !differences.is_empty(),
                "dx init --apply writes every file of {lang}/tests/consumer; delete the line {line:?} from {PENDING}"
            );
        } else {
            assert!(
                differences.is_empty(),
                "dx init --apply does not write {lang}/tests/consumer as checked in\n{}",
                differences.join("\n")
            );
        }
    }

    #[test]
    fn case_filter_names_conformance_case() {
        let filter = dx_testing::env_text("DX_CONFORMANCE_CASE_FILTER");
        let crate_name = module_path!().split("::").next().unwrap_or_default();
        let path = core::any::type_name_of_val(&conformance_case);
        assert_eq!(
            path.strip_prefix(crate_name)
                .and_then(|rest| rest.strip_prefix("::")),
            Some(filter.as_str())
        );
    }
}
