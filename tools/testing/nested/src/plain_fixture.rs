use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use crate::{Case, footprint, plain_consumer};

pub fn check_fixture(
    lang: &str,
    module_bazel: &str,
    files: &[String],
    graph_json: &str,
    lock_text: &str,
    external_dir: &Path,
    budget: &Value,
) -> Result<(), String> {
    let names: Vec<&str> = files.iter().map(String::as_str).collect();
    let mut problems = Vec::new();
    if let Err(error) = plain_consumer::check_plain_consumer(lang, module_bazel, &names) {
        problems.push(error);
    }
    match footprint::measure(graph_json, lock_text, external_dir) {
        Ok(measured) => {
            if let Err(error) = footprint::check_budget(&measured, budget) {
                problems.push(error.to_string());
            }
        }
        Err(error) => problems.push(error),
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

#[must_use]
pub fn fixture_files(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    collect(root, "", &mut found);
    found.sort();
    found
}

fn collect(dir: &Path, prefix: &str, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{prefix}{name}");
        if entry.path().is_dir() {
            found.push(relative.clone());
            collect(&entry.path(), &format!("{relative}/"), found);
        } else {
            found.push(relative);
        }
    }
}

pub fn measure_case(case: &Case) -> Result<footprint::Footprint, String> {
    let graph = run_ok(case, &["mod", "graph", "--output=json"], "mod graph")?;
    let info = run_ok(case, &["info", "output_base"], "info output_base")?;
    let external = std::path::PathBuf::from(info.stdout.trim()).join("external");
    let lock = dx_testing::read_text(&case.root().join("MODULE.bazel.lock"));
    footprint::measure(&graph.stdout, &lock, &external)
}

pub fn measure_warm(case: &Case) -> Result<footprint::Warm, String> {
    let dump = run_ok(
        case,
        &[
            "dump",
            "--skyframe=value",
            "--skykey_filter=^REGISTERED_TOOLCHAINS:",
        ],
        "dump registered toolchains",
    )?;
    let config = run_ok(case, &["config", "--output=json"], "config")?;
    let heap = run_ok(
        case,
        &["info", "used-heap-size-after-gc"],
        "info used-heap-size-after-gc",
    )?;
    footprint::measure_warm(&dump.stdout, &config.stdout, &heap.stdout)
}

pub fn check_own_cc(resolution: &str) -> Result<(), String> {
    let selected: Vec<&str> = resolution
        .lines()
        .filter(|line| line.contains("Selected") && line.contains("tools/cpp:toolchain_type"))
        .collect();
    if selected.is_empty() {
        return Err(format!("no C++ toolchain selected:\n{resolution}"));
    }
    let foreign: Vec<&str> = selected
        .iter()
        .copied()
        .filter(|line| {
            !selected_repo(line)
                .is_some_and(|repo| repo.rsplit('+').next() == Some("local_config_cc"))
        })
        .collect();
    if foreign.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "C++ toolchain is not local_config_cc:\n{}",
            foreign.join("\n")
        ))
    }
}

fn selected_repo(line: &str) -> Option<&str> {
    let label = line
        .split("-> toolchain ")
        .nth(1)?
        .split_whitespace()
        .next()?;
    label.trim_start_matches('@').split("//").next()
}

pub fn assert_own_cc(case: &Case, target: &str) -> Result<(), String> {
    let run = run_ok(
        case,
        &[
            "cquery",
            "--color=no",
            "--curses=no",
            "--toolchain_resolution_debug=@bazel_tools//tools/cpp:toolchain_type",
            target,
        ],
        "cquery toolchain resolution",
    )?;
    check_own_cc(&run.combined()).map_err(|error| format!("{target}: {error}"))
}

const PREBUILT_RUNTIMES_REPO: &str = "llvm_prebuilt_runtimes_";

fn list(value: Option<&Value>) -> &[Value] {
    value
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// Returns the input paths of the actions of `owner` with `mnemonic` in an `aquery --output=jsonproto` result.
pub fn action_inputs(
    aquery: &str,
    owner: &str,
    mnemonic: &str,
) -> Result<BTreeSet<String>, String> {
    let graph: Value =
        serde_json::from_str(aquery).map_err(|error| format!("aquery jsonproto: {error}"))?;
    let entries = |key: &str| list(graph.get(key));
    let id = |entry: &Value, key: &str| entry.get(key).and_then(Value::as_u64).unwrap_or(0);
    let ids = |entry: &Value, key: &str| -> Vec<u64> {
        list(entry.get(key))
            .iter()
            .filter_map(Value::as_u64)
            .collect()
    };
    let fragments: BTreeMap<u64, (&str, u64)> = entries("pathFragments")
        .iter()
        .map(|entry| {
            let label = entry
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or_default();
            (id(entry, "id"), (label, id(entry, "parentId")))
        })
        .collect();
    let artifacts: BTreeMap<u64, u64> = entries("artifacts")
        .iter()
        .map(|entry| (id(entry, "id"), id(entry, "pathFragmentId")))
        .collect();
    let depsets: BTreeMap<u64, &Value> = entries("depSetOfFiles")
        .iter()
        .map(|entry| (id(entry, "id"), entry))
        .collect();
    let path = |fragment: u64| -> Result<String, String> {
        let mut labels = Vec::new();
        let mut next = fragment;
        while next != 0 {
            let (label, parent) = fragments
                .get(&next)
                .ok_or(format!("aquery jsonproto: no path fragment {next}"))?;
            if labels.len() > fragments.len() {
                return Err(format!("aquery jsonproto: path fragment {fragment} loops"));
            }
            labels.push(*label);
            next = *parent;
        }
        labels.reverse();
        Ok(labels.join("/"))
    };
    let mut inputs = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let owners: BTreeSet<u64> = entries("targets")
        .iter()
        .filter(|target| {
            target
                .get("label")
                .and_then(Value::as_str)
                .is_some_and(|label| label.trim_start_matches('@') == owner)
        })
        .map(|target| id(target, "id"))
        .collect();
    let mut pending: Vec<u64> = entries("actions")
        .iter()
        .filter(|action| owners.contains(&id(action, "targetId")))
        .filter(|action| action.get("mnemonic").and_then(Value::as_str) == Some(mnemonic))
        .flat_map(|action| ids(action, "inputDepSetIds"))
        .collect();
    while let Some(depset) = pending.pop() {
        if !seen.insert(depset) {
            continue;
        }
        let entry = depsets
            .get(&depset)
            .ok_or(format!("aquery jsonproto: no depset {depset}"))?;
        for artifact in ids(entry, "directArtifactIds") {
            let fragment = artifacts
                .get(&artifact)
                .ok_or(format!("aquery jsonproto: no artifact {artifact}"))?;
            inputs.insert(path(*fragment)?);
        }
        pending.extend(ids(entry, "transitiveDepSetIds"));
    }
    Ok(inputs)
}

fn external_repo(path: &str) -> Option<&str> {
    let mut parts = path.split('/');
    parts.find(|part| *part == "external")?;
    parts.next()
}

fn from_prebuilt_runtimes(path: &str) -> bool {
    external_repo(path).is_some_and(|repo| {
        repo.rsplit('+')
            .next()
            .is_some_and(|name| name.starts_with(PREBUILT_RUNTIMES_REPO))
    })
}

fn only_prebuilt(
    inputs: &BTreeSet<String>,
    what: &str,
    matches: impl Fn(&str) -> bool,
) -> Result<(), String> {
    let found: Vec<&str> = inputs
        .iter()
        .map(String::as_str)
        .filter(|path| matches(path))
        .collect();
    if found.is_empty() {
        return Err(format!(
            "no {what} among the inputs:\n{}",
            inputs.iter().cloned().collect::<Vec<_>>().join("\n")
        ));
    }
    let source: Vec<&str> = found
        .iter()
        .copied()
        .filter(|path| !from_prebuilt_runtimes(path))
        .collect();
    if source.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{what} not from the prebuilt runtimes:\n{}",
            source.join("\n")
        ))
    }
}

/// Checks that the libc++ headers of the compiles and the builtins of the links come from the prebuilt runtimes repositories.
pub fn check_prebuilt_runtimes(
    compile: &BTreeSet<String>,
    link: &BTreeSet<String>,
) -> Result<(), String> {
    only_prebuilt(compile, "libc++ headers", |path| {
        path.split('/').any(|part| part.starts_with("libcxx"))
    })?;
    only_prebuilt(link, "compiler-rt builtins", |path| {
        path.rsplit('/')
            .next()
            .is_some_and(|name| name.contains("clang_rt.builtins"))
    })
}

/// Checks the compile and link of a rules_dx `cc_binary`, which builds in its `<name>_upstream` target.
pub fn assert_prebuilt_runtimes(case: &Case, target: &str) -> Result<(), String> {
    let owner = format!("{target}_upstream");
    let query = format!("mnemonic('CppCompile|CppLink', deps({target}, 1))");
    let run = run_ok(
        case,
        &[
            "aquery",
            "--output=jsonproto",
            "--include_commandline=false",
            &query,
        ],
        "aquery runtimes",
    )?;
    let compile = action_inputs(&run.stdout, &owner, "CppCompile")?;
    let link = action_inputs(&run.stdout, &owner, "CppLink")?;
    check_prebuilt_runtimes(&compile, &link).map_err(|error| format!("{owner}: {error}"))
}

fn run_ok(case: &Case, args: &[&str], what: &str) -> Result<dx_testing::Run, String> {
    let run = case.bazel(args);
    if run.status.code() == Some(0) {
        Ok(run)
    } else {
        Err(format!("{what}: {}", run.combined()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const GRAPH: &str = r#"{"name":"consumer","version":"","dependencies":[
        {"name":"rules_lua","version":"0.0.0","dependencies":[{"name":"a","version":"1"}]}]}"#;
    const LOCK: &str = r#"{"moduleExtensions":{"//a:b.bzl%x":{}}}"#;

    fn module(dep: &str) -> String {
        format!("module(name = \"consumer\")\nbazel_dep(name = \"{dep}\", version = \"0.0.0\")\n")
    }

    fn external() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        for name in ["rules_lua+", "a+"] {
            std::fs::create_dir_all(dir.path().join(name)).expect("repo");
        }
        dir
    }

    fn budget(modules: u64) -> Value {
        let lock_bytes = LOCK.len();
        json!({"modules": modules, "lock_bytes": lock_bytes, "lock_extensions": 1, "external_repos": 2})
    }

    fn check(dep: &str, files: &[&str], budget: &Value) -> Result<(), String> {
        let dir = external();
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        check_fixture("lua", &module(dep), &files, GRAPH, LOCK, dir.path(), budget)
    }

    #[test]
    fn accepts_a_clean_fixture() {
        assert_eq!(check("rules_lua", &["BUILD.bazel"], &budget(2)), Ok(()));
    }

    #[test]
    fn rejects_the_dx_bazelrc() {
        let error = check("rules_lua", &[".dx/bazelrc"], &budget(2)).expect_err("dx");
        assert!(error.contains(".dx/bazelrc"), "{error}");
    }

    #[test]
    fn rejects_a_rules_dx_dep() {
        let error = check("rules_dx", &[], &budget(2)).expect_err("dep");
        assert!(error.contains("rules_dx"), "{error}");
    }

    #[test]
    fn rejects_an_exceeded_budget() {
        let error = check("rules_lua", &[], &budget(1)).expect_err("budget");
        assert!(error.contains("above the budget"), "{error}");
    }

    #[test]
    fn accepts_a_high_budget() {
        assert_eq!(check("rules_lua", &[], &budget(3)), Ok(()));
    }

    const SELECTED: &str = "INFO: ToolchainResolution: Target platform @@platforms//host:host: Selected execution platform @@platforms//host:host, type @@bazel_tools//tools/cpp:toolchain_type -> toolchain ";

    #[test]
    fn accepts_local_config_cc() {
        let text = format!(
            "{SELECTED}@@rules_cc++cc_configure_extension+local_config_cc//:cc-compiler-k8\n"
        );
        assert_eq!(check_own_cc(&text), Ok(()));
    }

    #[test]
    fn rejects_a_rules_dx_cc_toolchain() {
        let text = format!(
            "{SELECTED}@@rules_cc++cc_configure_extension+local_config_cc//:cc-compiler-k8\n{SELECTED}@@llvm+//toolchain:cc\n"
        );
        let error = check_own_cc(&text).expect_err("llvm");
        assert!(
            error.contains("@@llvm+//toolchain:cc") && !error.contains("cc-compiler-k8"),
            "{error}"
        );
    }

    #[test]
    fn rejects_a_lookalike_repo() {
        let text = format!("{SELECTED}@@other+local_config_cc_x//:cc\n");
        assert!(check_own_cc(&text).is_err());
    }

    #[test]
    fn rejects_no_selection() {
        let error = check_own_cc("INFO: nothing\n").expect_err("empty");
        assert!(error.contains("no C++ toolchain"), "{error}");
    }

    fn aquery(headers: &str, builtins: &str) -> String {
        json!({
            "artifacts": [
                {"id": 1, "pathFragmentId": 3},
                {"id": 2, "pathFragmentId": 5},
                {"id": 3, "pathFragmentId": 6},
                {"id": 4, "pathFragmentId": 7},
            ],
            "targets": [
                {"id": 1, "label": "//main:app_upstream"},
                {"id": 2, "label": "//main:app"},
            ],
            "actions": [
                {"targetId": 1, "mnemonic": "CppCompile", "inputDepSetIds": [1]},
                {"targetId": 1, "mnemonic": "CppLink", "inputDepSetIds": [2]},
                {"targetId": 2, "mnemonic": "CppLink", "inputDepSetIds": [4]},
            ],
            "depSetOfFiles": [
                {"id": 1, "directArtifactIds": [1], "transitiveDepSetIds": [3]},
                {"id": 2, "directArtifactIds": [2]},
                {"id": 3, "directArtifactIds": [3]},
                {"id": 4, "directArtifactIds": [4]},
            ],
            "pathFragments": [
                {"id": 1, "label": "external"},
                {"id": 2, "label": headers, "parentId": 1},
                {"id": 3, "label": "libcxx_headers_include_search_directory", "parentId": 2},
                {"id": 4, "label": builtins, "parentId": 1},
                {"id": 5, "label": "libclang_rt.builtins.a", "parentId": 4},
                {"id": 6, "label": "main.cc"},
                {"id": 7, "label": "libclang_rt.builtins.a", "parentId": 8},
                {"id": 8, "label": "src"},
            ],
        })
        .to_string()
    }

    const PREBUILT: &str = "llvm++llvm+llvm_prebuilt_runtimes_linux_x86_64_gnu_2_28";
    const OWNER: &str = "//main:app_upstream";

    fn runtimes(text: &str) -> Result<(), String> {
        let compile = action_inputs(text, OWNER, "CppCompile")?;
        let link = action_inputs(text, OWNER, "CppLink")?;
        check_prebuilt_runtimes(&compile, &link)
    }

    #[test]
    fn collects_direct_and_transitive_inputs() {
        let inputs =
            action_inputs(&aquery(PREBUILT, PREBUILT), OWNER, "CppCompile").expect("inputs");
        assert_eq!(
            inputs.into_iter().collect::<Vec<_>>(),
            [
                format!("external/{PREBUILT}/libcxx_headers_include_search_directory"),
                "main.cc".to_owned(),
            ]
        );
    }

    #[test]
    fn accepts_prebuilt_headers_and_builtins() {
        assert_eq!(runtimes(&aquery(PREBUILT, PREBUILT)), Ok(()));
    }

    #[test]
    fn rejects_source_built_headers() {
        let error = runtimes(&aquery("llvm++llvm+llvm-project", PREBUILT)).expect_err("headers");
        assert!(
            error.contains("libc++ headers not from the prebuilt"),
            "{error}"
        );
    }

    #[test]
    fn rejects_source_built_builtins() {
        let error = runtimes(&aquery(PREBUILT, "llvm++llvm+llvm-project")).expect_err("builtins");
        assert!(
            error.contains("compiler-rt builtins not from the prebuilt"),
            "{error}"
        );
    }

    #[test]
    fn rejects_missing_builtins() {
        let text = aquery(PREBUILT, PREBUILT).replace("\"CppLink\"", "\"Other\"");
        let error = runtimes(&text).expect_err("missing");
        assert!(error.contains("no compiler-rt builtins"), "{error}");
    }

    #[test]
    fn rejects_a_dangling_depset() {
        let text = json!({
            "targets": [{"id": 1, "label": "@@//main:app_upstream"}],
            "actions": [{"targetId": 1, "mnemonic": "CppLink", "inputDepSetIds": [9]}],
        })
        .to_string();
        let error = action_inputs(&text, OWNER, "CppLink").expect_err("dangling");
        assert!(error.contains("no depset 9"), "{error}");
    }

    #[test]
    fn lists_dotfiles_and_directories() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".dx")).expect("dir");
        std::fs::write(dir.path().join(".dx/bazelrc"), "").expect("file");
        std::fs::write(dir.path().join("BUILD.bazel"), "").expect("file");
        assert_eq!(
            fixture_files(dir.path()),
            [".dx", ".dx/bazelrc", "BUILD.bazel"]
        );
    }
}
