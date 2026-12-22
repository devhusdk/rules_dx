extern crate alloc;

mod cc;
mod dotnet;
mod go;
mod jdk;
mod link;
mod python;
mod rust_analyzer;
mod typescript;

use alloc::collections::BTreeMap;
use dx_error::DxError;
use std::fmt;
use std::path::{Path, PathBuf};

pub use link::link;

pub const IDE_DIR: &str = ".cache/dx/ide";
pub const STATE_FILE: &str = ".cache/dx/ide/state.json";
macro_rules! rust_analyzer_dir {
    () => {
        "rust_analyzer"
    };
}
macro_rules! flycheck_file {
    () => {
        "flycheck.exe"
    };
}
macro_rules! discover_file {
    () => {
        "discover_bazel_rust_project.exe"
    };
}

pub const RUST_ANALYZER_DIR: &str = rust_analyzer_dir!();
pub const FLYCHECK_FILE: &str = flycheck_file!();
pub const DISCOVER_FILE: &str = discover_file!();
pub const OUTPUTS: [&str; 9] = [
    "cc",
    "cc/clangd",
    "dotnet/root",
    "jdk/home",
    "python/python",
    "python/site-packages",
    concat!(rust_analyzer_dir!(), "/", flycheck_file!()),
    concat!(rust_analyzer_dir!(), "/", discover_file!()),
    "typescript/lib",
];

const PLUGINS: &[&Plugin] = &[
    &python::PLUGIN,
    &typescript::PLUGIN,
    &cc::PLUGIN,
    &jdk::PLUGIN,
    &dotnet::PLUGIN,
    &go::PLUGIN,
    &rust_analyzer::PLUGIN,
];

pub struct Ctx<'a> {
    pub dir: &'a Path,
    pub outputs: &'a [PathBuf],
    pub runner: &'a dyn Runner,
    pub workspace: &'a Path,
}

impl fmt::Debug for Ctx<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ctx")
            .field("dir", &self.dir)
            .field("outputs", &self.outputs)
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Plugin {
    pub commands: &'static [(&'static str, &'static str)],
    pub extensions: &'static [&'static str],
    pub name: &'static str,
    pub outputs: &'static [&'static str],
    pub write: fn(&Ctx<'_>) -> Result<(), DxError>,
}

impl Plugin {
    #[inline]
    pub fn labels(&self) -> Result<Vec<&'static str>, DxError> {
        self.commands
            .iter()
            .map(|&(lang, tool)| {
                dx_families::command(lang, tool)
                    .map(dx_families::repo_relative)
                    .ok_or_else(|| {
                        DxError::infra(format!("{lang}/lang.json has no {tool} command"))
                    })
            })
            .collect()
    }
}

pub trait Runner {
    fn aquery(&self, expr: &str) -> Result<String, DxError>;
    fn build(&self, labels: &[String]) -> Result<Vec<PathBuf>, DxError>;
    fn build_group(&self, labels: &[String], group: &str) -> Result<Vec<PathBuf>, DxError>;
    fn execution_root(&self) -> Result<PathBuf, DxError>;
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct Report {
    pub failed: Vec<(String, String)>,
    pub ran: bool,
}

impl Report {
    #[must_use]
    #[inline]
    pub fn warning(&self) -> Option<String> {
        if self.failed.is_empty() {
            return None;
        }
        let list: Vec<String> = self
            .failed
            .iter()
            .map(|item| format!("{}: {}", item.0, item.1))
            .collect();
        Some(format!("ide refresh failed: {}", list.join("; ")))
    }
}

struct State {
    digest: String,
    errors: Vec<String>,
    ok: Vec<String>,
}

#[inline]
pub fn refresh(workspace: &Path, runner: &dyn Runner) -> Result<Report, DxError> {
    refresh_with(workspace, runner, PLUGINS)
}

fn refresh_with(
    workspace: &Path,
    runner: &dyn Runner,
    plugins: &[&Plugin],
) -> Result<Report, DxError> {
    let mut extensions = Vec::new();
    collect_extensions(workspace, &mut extensions);
    let active: Vec<&Plugin> = plugins
        .iter()
        .copied()
        .filter(|plugin| {
            plugin
                .extensions
                .iter()
                .any(|item| extensions.iter().any(|x| x == item))
        })
        .collect();
    let digest = inputs_digest(workspace, &active);
    let state_path = workspace.join(STATE_FILE);
    if let Some(old) = read_state(&state_path) {
        let complete = active
            .iter()
            .all(|plugin| missing_outputs_of(workspace, plugin).is_empty());
        if old.digest == digest && old.errors.is_empty() && complete {
            return Ok(Report::default());
        }
    }
    remove_stale(workspace, plugins, &active);
    let mut labels: Vec<String> = Vec::new();
    for plugin in &active {
        for label in plugin.labels()? {
            if !labels.iter().any(|item| item == label) {
                labels.push(label.to_owned());
            }
        }
    }
    let built = if labels.is_empty() {
        Ok(Vec::new())
    } else {
        runner.build(&labels)
    };
    let mut report = Report {
        failed: Vec::new(),
        ran: true,
    };
    let mut results = BTreeMap::new();
    for plugin in &active {
        let result = match built.as_ref() {
            Ok(outputs) => {
                let dir = workspace.join(IDE_DIR).join(plugin.name);
                (plugin.write)(&Ctx {
                    dir: &dir,
                    outputs,
                    runner,
                    workspace,
                })
            }
            Err(error) => Err(error.clone()),
        };
        let _unused = match result {
            Ok(()) => results.insert(plugin.name.to_owned(), "ok".to_owned()),
            Err(error) => {
                let message = error.message().to_owned();
                report
                    .failed
                    .push((plugin.name.to_owned(), message.clone()));
                results.insert(plugin.name.to_owned(), message)
            }
        };
    }
    write_state(&state_path, &digest, &results)?;
    Ok(report)
}

fn collect_extensions(dir: &Path, found: &mut Vec<String>) {
    let ignored = bazelignore(dir);
    walk(dir, dir, &ignored, found);
}

fn bazelignore(root: &Path) -> Vec<PathBuf> {
    std::fs::read(root.join(".bazelignore"))
        .map(|bytes| {
            String::from_utf8_lossy(&bytes)
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .map(|line| root.join(line.trim_end_matches('/')))
                .collect()
        })
        .unwrap_or_default()
}

fn walk(root: &Path, dir: &Path, ignored: &[PathBuf], found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            let skip = name == ".git"
                || dx_path::state::is_dx_dir(&path)
                || (dir == root && name.starts_with("bazel-"))
                || ignored.contains(&path);
            if !skip {
                walk(root, &path, ignored, found);
            }
        } else if let Some(ext) = path.extension().and_then(|item| item.to_str()) {
            let lower = ext.to_ascii_lowercase();
            if !found.contains(&lower) {
                found.push(lower);
            }
        }
    }
}

fn inputs_digest(workspace: &Path, active: &[&Plugin]) -> String {
    let mut bytes = Vec::new();
    let python_lock = python::lock_name();
    let python_active = active
        .iter()
        .any(|plugin| plugin.name == python::PLUGIN.name);
    let mut files = vec!["MODULE.bazel", "MODULE.bazel.lock"];
    if python_active && !python_lock.is_empty() {
        files.push(python_lock);
    }
    for file in files {
        bytes.extend_from_slice(file.as_bytes());
        bytes.push(0);
        bytes.extend(std::fs::read(workspace.join(file)).unwrap_or_default());
        bytes.push(0);
    }
    for plugin in active {
        bytes.extend_from_slice(plugin.name.as_bytes());
        bytes.push(0);
    }
    dx_digest::sha256_hex(&bytes)
}

fn read_state(path: &Path) -> Option<State> {
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let digest = value.get("digest")?.as_str()?.to_owned();
    let plugins = value.get("plugins")?.as_object()?;
    let errors = plugins
        .values()
        .filter_map(serde_json::Value::as_str)
        .filter(|status| *status != "ok")
        .map(str::to_owned)
        .collect();
    let ok = plugins
        .iter()
        .filter(|&(_, status)| status.as_str() == Some("ok"))
        .map(|(name, _)| name.clone())
        .collect();
    Some(State { digest, errors, ok })
}

fn write_state(
    path: &Path,
    digest: &str,
    results: &BTreeMap<String, String>,
) -> Result<(), DxError> {
    let state = serde_json::json!({ "digest": digest, "plugins": results });
    let mut text =
        serde_json::to_string_pretty(&state).map_err(|error| DxError::infra(error.to_string()))?;
    text.push('\n');
    dx_atomic_fs::write_atomic(path, text.as_bytes())
        .map_err(|error| DxError::from_io(format!("writing {STATE_FILE}: {error}"), &error))
}

fn remove_stale(workspace: &Path, all: &[&Plugin], active: &[&Plugin]) {
    for plugin in all {
        if !active.iter().any(|item| item.name == plugin.name) {
            dx_atomic_fs::discard_dir(workspace.join(IDE_DIR).join(plugin.name));
        }
    }
}

#[must_use]
#[inline]
pub fn failed_plugins(workspace: &Path) -> Option<Vec<(String, String)>> {
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(workspace.join(STATE_FILE)).ok()?).ok()?;
    let plugins = value.get("plugins")?.as_object()?;
    Some(
        plugins
            .iter()
            .filter_map(|(name, status)| Some((name.clone(), status.as_str()?.to_owned())))
            .filter(|entry| entry.1 != "ok")
            .collect(),
    )
}

fn missing_outputs_of(workspace: &Path, plugin: &Plugin) -> Vec<String> {
    plugin
        .outputs
        .iter()
        .map(|output| format!("{IDE_DIR}/{}/{output}", plugin.name))
        .filter(|path| std::fs::symlink_metadata(workspace.join(path)).is_err())
        .collect()
}

#[must_use]
#[inline]
pub fn missing_outputs(workspace: &Path) -> Vec<String> {
    let Some(state) = read_state(&workspace.join(STATE_FILE)) else {
        return Vec::new();
    };
    PLUGINS
        .iter()
        .filter(|plugin| state.ok.iter().any(|name| name == plugin.name))
        .flat_map(|plugin| missing_outputs_of(workspace, plugin))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;
    #[cfg(unix)]
    use std::ffi::OsStr;

    const AQUERY: &str = r#"{"targets":[{"id":1,"label":"//:a"}],"actions":[{"mnemonic":"CppCompile","arguments":["clang","-c","a.cc"],"targetId":1}]}"#;

    struct Fake {
        aquery: String,
        calls: Cell<usize>,
        groups: Vec<PathBuf>,
        lib: PathBuf,
    }

    impl Runner for Fake {
        fn aquery(&self, _expr: &str) -> Result<String, DxError> {
            Ok(self.aquery.clone())
        }

        fn build(&self, _labels: &[String]) -> Result<Vec<PathBuf>, DxError> {
            self.calls.set(self.calls.get() + 1);
            Ok(vec![
                self.lib.join("clangd"),
                self.lib.join("identity.cc_identity.json"),
                self.lib.join("identity_exec.cc_identity.json"),
                self.lib.clone(),
            ])
        }

        fn build_group(&self, _labels: &[String], _group: &str) -> Result<Vec<PathBuf>, DxError> {
            Ok(self.groups.clone())
        }

        fn execution_root(&self) -> Result<PathBuf, DxError> {
            Ok(self.lib.clone())
        }
    }

    #[cfg(unix)]
    struct RustRunner {
        files: Vec<PathBuf>,
    }

    #[cfg(unix)]
    impl Runner for RustRunner {
        fn aquery(&self, _expr: &str) -> Result<String, DxError> {
            Ok(String::new())
        }

        fn build(&self, _labels: &[String]) -> Result<Vec<PathBuf>, DxError> {
            Ok(self.files.clone())
        }

        fn build_group(&self, _labels: &[String], _group: &str) -> Result<Vec<PathBuf>, DxError> {
            Ok(Vec::new())
        }

        fn execution_root(&self) -> Result<PathBuf, DxError> {
            Ok(PathBuf::new())
        }
    }

    #[test]
    fn ide_dir_is_the_local_ide_dir() {
        use dx_path::state::{IDE, LOCAL_DIR};
        assert_eq!(IDE_DIR, format!("{LOCAL_DIR}/{IDE}"));
        assert_eq!(STATE_FILE, format!("{IDE_DIR}/state.json"));
    }

    #[test]
    fn every_plugin_command_resolves() {
        for plugin in PLUGINS {
            for &(lang, tool) in plugin.commands {
                assert!(
                    dx_families::command(lang, tool).is_some(),
                    "{}: {lang}/lang.json has no {tool} command",
                    plugin.name
                );
            }
        }
        assert!(
            PLUGINS
                .iter()
                .flat_map(|plugin| plugin.labels().expect("labels"))
                .any(|label| label == "go/private/ide:gopackagesdriver")
        );
    }

    fn fake(root: &Path) -> Fake {
        let lib = root.join("store").join("typescript");
        std::fs::create_dir_all(lib.join("lib")).expect("lib");
        Fake {
            aquery: String::new(),
            calls: Cell::new(0),
            groups: Vec::new(),
            lib,
        }
    }

    fn fail(_: &Ctx<'_>) -> Result<(), DxError> {
        Err(DxError::failure("boom"))
    }

    fn cc_runner(root: &Path) -> Fake {
        let mut runner = fake(root);
        std::fs::write(runner.lib.join("clangd"), "").expect("clangd");
        std::fs::write(
            runner.lib.join("identity.cc_identity.json"),
            r#"{"configuration":"k8-fastbuild","compiler":"clang","family":"clang","driver":"gnu","abi":"itanium","target":"x86_64-linux-gnu"}"#,
        )
        .expect("identity");
        std::fs::write(
            runner.lib.join("identity_exec.cc_identity.json"),
            r#"{"configuration":"k8-opt-exec-ST-0","compiler":"clang","family":"clang","driver":"gnu","abi":"itanium","target":"x86_64-linux-gnu"}"#,
        )
        .expect("exec identity");
        runner.aquery = AQUERY.to_owned();
        runner
    }

    #[test]
    fn cc_writes_the_database_and_links_clangd_once() {
        let scratch = dx_test_scratch::tempdir("dx-ide-cc-");
        let root = scratch.path();
        let runner = cc_runner(root);
        let _unused = refresh(root, &runner).expect("no cc");
        assert!(!root.join(".cache/dx/ide/cc").exists());
        std::fs::write(root.join("a.cc"), "").expect("cc");
        let first = refresh(root, &runner).expect("first");
        assert_eq!(first.failed, []);
        assert!(first.ran);
        let text = std::fs::read_to_string(root.join(".cache/dx/ide/cc/compile_commands.json"))
            .expect("database");
        assert!(text.contains("a.cc"), "{text}");
        assert!(root.join(".cache/dx/ide/cc/clangd").exists());
        assert!(!refresh(root, &runner).expect("second").ran);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn cc_database_leaves_layering_to_the_compile() {
        let scratch = dx_test_scratch::tempdir("dx-ide-cc-layering-");
        let root = scratch.path();
        let mut runner = cc_runner(root);
        runner.aquery = r#"{"targets":[{"id":1,"label":"//:a"}],"actions":[{"mnemonic":"CppCompile","arguments":["clang","-DX=1","-fmodules-strict-decluse","-fmodule-name=//:a","-fmodule-map-file=bazel-out/k8/bin/a.cppmap","-c","a.cc"],"targetId":1}]}"#.to_owned();
        std::fs::write(root.join("a.cc"), "").expect("cc");
        assert_eq!(refresh(root, &runner).expect("refresh").failed, []);
        let text = std::fs::read_to_string(root.join(".cache/dx/ide/cc/compile_commands.json"))
            .expect("database");
        let entries: Vec<cc_context::Entry> = serde_json::from_str(&text).expect("json");
        let arguments: Vec<Vec<String>> =
            entries.into_iter().map(|entry| entry.arguments).collect();
        assert_eq!(arguments, [["clang", "-DX=1", "-c", "a.cc"]]);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn plugin_errors_are_failure_when_not_built_and_infra_when_the_write_fails() {
        let scratch = dx_test_scratch::tempdir("dx-ide-kinds-");
        let root = scratch.path();
        let runner = fake(root);
        let dir = root.join("out");
        let not_built = (typescript::PLUGIN.write)(&Ctx {
            dir: &dir,
            outputs: &[],
            runner: &runner,
            workspace: root,
        })
        .unwrap_err();
        assert_eq!(not_built.kind(), dx_error::ErrorKind::Failure);
        let built = vec![PathBuf::from("typescript")];
        std::fs::write(&dir, "").expect("file in the way");
        let link_failed = (typescript::PLUGIN.write)(&Ctx {
            dir: &dir,
            outputs: &built,
            runner: &runner,
            workspace: root,
        })
        .unwrap_err();
        assert_eq!(link_failed.kind(), dx_error::ErrorKind::Infra);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn an_aquery_failure_fails_only_cc() {
        let scratch = dx_test_scratch::tempdir("dx-ide-cc-fail-");
        let root = scratch.path();
        let mut runner = cc_runner(root);
        std::fs::write(root.join("a.cc"), "").expect("cc");
        std::fs::write(root.join("b.ts"), "").expect("ts");
        runner.aquery = "not json".to_owned();
        let report = refresh(root, &runner).expect("refresh");
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, "cc");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn second_run_skips_bazel_and_a_new_module_runs_it_again() {
        let scratch = dx_test_scratch::tempdir("dx-ide-skip-");
        let root = scratch.path();
        std::fs::write(root.join("a.ts"), "").expect("ts");
        std::fs::write(root.join("MODULE.bazel"), "1").expect("module");
        let runner = fake(root);
        let first = refresh(root, &runner).expect("first");
        assert_eq!(first.failed, []);
        assert!(first.ran);
        assert!(!refresh(root, &runner).expect("second").ran);
        assert_eq!(runner.calls.get(), 1);
        std::fs::write(root.join("MODULE.bazel"), "2").expect("module");
        let _unused = refresh(root, &runner).expect("third");
        assert_eq!(runner.calls.get(), 2);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_failing_plugin_is_recorded_and_the_others_still_write() {
        let scratch = dx_test_scratch::tempdir("dx-ide-fail-");
        let root = scratch.path();
        std::fs::write(root.join("a.ts"), "").expect("ts");
        std::fs::write(root.join("b.bad"), "").expect("bad");
        let runner = fake(root);
        let bad = Plugin {
            commands: &[],
            extensions: &["bad"],
            name: "bad",
            outputs: &[],
            write: fail,
        };
        let report = refresh_with(root, &runner, &[&bad, &typescript::PLUGIN]).expect("ok");
        assert_eq!(report.failed, [("bad".to_owned(), "boom".to_owned())]);
        assert_eq!(
            failed_plugins(root),
            Some(vec![("bad".to_owned(), "boom".to_owned())])
        );
        assert!(root.join(".cache/dx/ide/typescript/lib").exists());
        assert!(
            refresh_with(root, &runner, &[&bad, &typescript::PLUGIN])
                .expect("retry")
                .ran
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_deleted_output_reruns_the_refresh_and_is_reported() {
        let scratch = dx_test_scratch::tempdir("dx-ide-missing-");
        let root = scratch.path();
        std::fs::write(root.join("a.ts"), "").expect("ts");
        let runner = fake(root);
        let _unused = refresh(root, &runner).expect("first");
        assert_eq!(missing_outputs(root), Vec::<String>::new());
        dx_test_scratch::remove_directory_link(&root.join(".cache/dx/ide/typescript/lib"))
            .expect("delete");
        assert_eq!(missing_outputs(root), [".cache/dx/ide/typescript/lib"]);
        assert!(refresh(root, &runner).expect("second").ran);
        assert_eq!(missing_outputs(root), Vec::<String>::new());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn typescript_needs_a_ts_file_and_stale_dirs_go() {
        let scratch = dx_test_scratch::tempdir("dx-ide-ts-");
        let root = scratch.path();
        let runner = fake(root);
        std::fs::create_dir_all(root.join(".cache/dx/ide/typescript")).expect("stale");
        std::fs::create_dir_all(root.join(".cache/dx/ide/rust")).expect("rust");
        let _unused1 = refresh(root, &runner).expect("empty tree");
        assert!(!root.join(".cache/dx/ide/typescript").exists());
        assert!(root.join(".cache/dx/ide/rust").exists());
        assert_eq!(runner.calls.get(), 0);
        std::fs::create_dir_all(root.join("src")).expect("src");
        std::fs::write(root.join("src/app.tsx"), "").expect("tsx");
        let _unused2 = refresh(root, &runner).expect("with ts");
        assert_eq!(runner.calls.get(), 1);
        assert_eq!(
            std::fs::read_link(root.join(".cache/dx/ide/typescript/lib")).expect("link"),
            runner.lib.join("lib")
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn python_links_the_interpreter_and_a_rerun_is_a_no_op() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-");
        let root = scratch.path();
        std::fs::write(root.join("main.py"), "").expect("py");
        let interpreter = root.join("store").join("python3");
        std::fs::create_dir_all(root.join("store")).expect("store");
        std::fs::write(&interpreter, "interpreter").expect("interpreter");
        let runner = Fake {
            aquery: String::new(),
            calls: Cell::new(0),
            groups: Vec::new(),
            lib: interpreter,
        };
        assert!(refresh(root, &runner).expect("first").ran);
        assert_eq!(
            std::fs::read_to_string(root.join(".cache/dx/ide/python/python")).expect("linked"),
            "interpreter"
        );
        assert!(!refresh(root, &runner).expect("second").ran);
        assert_eq!(runner.calls.get(), 1);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn python_links_the_locked_packages_so_they_import() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-site-");
        let root = scratch.path();
        std::fs::write(root.join("main.py"), "").expect("py");
        std::fs::write(
            root.join(python::lock_name()),
            "[[package]]\nname = \"requests\"\nsource = { registry = \"x\" }\n",
        )
        .expect("lock");
        let install = root.join("store").join("requests.install");
        let site = install.join("lib/python3.12/site-packages");
        std::fs::create_dir_all(site.join("requests")).expect("site");
        std::fs::write(site.join("requests/__init__.py"), "").expect("module");
        let interpreter = root.join("store").join("python3");
        std::fs::write(&interpreter, "").expect("interpreter");
        let runner = Fake {
            aquery: String::new(),
            calls: Cell::new(0),
            groups: vec![install],
            lib: interpreter,
        };
        let report = refresh(root, &runner).expect("refresh");
        assert_eq!(report.failed, []);
        let linked = root.join(".cache/dx/ide/python/site-packages");
        assert!(linked.join("requests/__init__.py").exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn jdk_links_the_home_for_java_and_kotlin_and_reruns_as_a_no_op() {
        let scratch = dx_test_scratch::tempdir("dx-ide-jdk-");
        let root = scratch.path();
        let mut runner = fake(root);
        let home = root.join("store").join("jdk");
        std::fs::create_dir_all(home.join("bin")).expect("bin");
        std::fs::write(home.join("bin/java"), "").expect("java");
        runner.lib = home.join("bin/java");
        let _unused = refresh(root, &runner).expect("no java");
        assert!(!root.join(".cache/dx/ide/jdk").exists());
        std::fs::write(root.join("App.kt"), "").expect("kt");
        let first = refresh(root, &runner).expect("first");
        assert_eq!(first.failed, []);
        assert_eq!(
            std::fs::read_link(root.join(".cache/dx/ide/jdk/home")).expect("link"),
            home
        );
        assert!(!refresh(root, &runner).expect("second").ran);
        std::fs::remove_file(root.join("App.kt")).expect("rm");
        std::fs::remove_dir_all(root.join(".cache/dx/ide")).expect("rm ide");
        std::fs::write(root.join("App.scala"), "").expect("scala");
        assert_eq!(refresh(root, &runner).expect("scala").failed, []);
        assert!(root.join(".cache/dx/ide/jdk/home").exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn dotnet_links_the_sdk_root_for_csharp_and_reruns_as_a_no_op() {
        let scratch = dx_test_scratch::tempdir("dx-ide-dotnet-");
        let root = scratch.path();
        let mut runner = fake(root);
        let sdk = root.join("store").join("dotnet");
        std::fs::create_dir_all(&sdk).expect("sdk");
        std::fs::write(sdk.join("dotnet"), "").expect("dotnet");
        runner.lib = sdk.join("dotnet");
        let _unused = refresh(root, &runner).expect("no dotnet");
        assert!(!root.join(".cache/dx/ide/dotnet").exists());
        std::fs::write(root.join("Program.cs"), "").expect("cs");
        let first = refresh(root, &runner).expect("first");
        assert_eq!(first.failed, []);
        assert_eq!(
            std::fs::read_link(root.join(".cache/dx/ide/dotnet/root")).expect("link"),
            sdk
        );
        assert!(!refresh(root, &runner).expect("second").ran);
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn go_writes_an_executable_driver_wrapper_and_a_rerun_is_a_no_op() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = dx_test_scratch::tempdir("dx-ide-go-");
        let root = scratch.path();
        std::fs::write(root.join("main.go"), "").expect("go");
        let mut runner = fake(root);
        runner.lib = root.join("store").join("gopackagesdriver");
        let first = refresh(root, &runner).expect("first");
        assert_eq!(first.failed, []);
        let path = root.join(".cache/dx/ide/go/gopackagesdriver");
        let text = std::fs::read_to_string(&path).expect("wrapper");
        assert!(text.contains("BUILD_WORKSPACE_DIRECTORY="), "{text}");
        assert!(text.contains("store/gopackagesdriver"), "{text}");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o111, 0o111);
        assert!(!refresh(root, &runner).expect("second").ran);
        assert_eq!(runner.calls.get(), 1);
        assert_eq!(missing_outputs(root), Vec::<String>::new());
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(windows)]
    fn go_writes_a_cmd_driver_wrapper_that_runs() {
        let scratch = dx_test_scratch::tempdir("dx-ide-go-");
        let root = scratch.path().join("a%b");
        std::fs::create_dir_all(root.join("store")).expect("store");
        std::fs::write(root.join("main.go"), "").expect("go");
        let driver = root.join("store").join("gopackagesdriver.exe");
        std::fs::write(&driver, "").expect("driver");
        let mut runner = fake(&root);
        runner.lib = driver;
        let first = refresh(&root, &runner).expect("first");
        assert_eq!(first.failed, []);
        let dir = root.join(".cache/dx/ide/go");
        let wrapper = dir.join("gopackagesdriver.cmd");
        let text = std::fs::read_to_string(&wrapper).expect("wrapper");
        assert!(text.contains("BUILD_WORKSPACE_DIRECTORY="), "{text}");
        assert!(text.contains("a%%b"), "{text}");
        assert!(!dir.join("gopackagesdriver").exists());
        assert_eq!(missing_outputs(&root), Vec::<String>::new());
        assert!(!refresh(&root, &runner).expect("second").ran);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn upper_case_extensions_count() {
        let scratch = dx_test_scratch::tempdir("dx-ide-case-");
        let root = scratch.path();
        std::fs::write(root.join("App.TS"), "").expect("ts");
        let runner = fake(root);
        assert!(refresh(root, &runner).expect("refresh").ran);
        assert_eq!(runner.calls.get(), 1);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_nested_bazel_named_directory_is_scanned() {
        let scratch = dx_test_scratch::tempdir("dx-ide-nested-bazel-");
        let root = scratch.path();
        std::fs::create_dir_all(root.join("tools/bazel-lint")).expect("dir");
        std::fs::write(root.join("tools/bazel-lint/app.ts"), "").expect("ts");
        let runner = fake(root);
        assert!(refresh(root, &runner).expect("refresh").ran);
        assert_eq!(runner.calls.get(), 1);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn an_unknown_command_is_an_error_not_a_panic() {
        let scratch = dx_test_scratch::tempdir("dx-ide-unknown-");
        let root = scratch.path();
        std::fs::write(root.join("app.ts"), "").expect("ts");
        let plugin = Plugin {
            commands: &[("nope", "nope")],
            extensions: &["ts"],
            name: "bogus",
            outputs: &[],
            write: fail,
        };
        let runner = fake(root);
        let error = refresh_with(root, &runner, &[&plugin]).unwrap_err();
        assert!(error.message().contains("nope/lang.json"), "{error:?}");
        assert_eq!(runner.calls.get(), 0);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_bazelignore_with_a_non_utf8_byte_still_applies() {
        let scratch = dx_test_scratch::tempdir("dx-ide-ignore-bytes-");
        let root = scratch.path();
        std::fs::write(root.join(".bazelignore"), b"# caf\xe9\nnode_modules\n").expect("ignore");
        std::fs::create_dir_all(root.join("node_modules/x")).expect("dir");
        std::fs::write(root.join("node_modules/x/index.ts"), "").expect("ts");
        let runner = fake(root);
        let _unused = refresh(root, &runner).expect("refresh");
        assert_eq!(runner.calls.get(), 0);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_root_bazel_named_directory_is_skipped() {
        let scratch = dx_test_scratch::tempdir("dx-ide-root-bazel-");
        let root = scratch.path();
        std::fs::create_dir_all(root.join("bazel-out")).expect("dir");
        std::fs::write(root.join("bazel-out/app.ts"), "").expect("ts");
        let runner = fake(root);
        let _unused = refresh(root, &runner).expect("refresh");
        assert_eq!(runner.calls.get(), 0);
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn go_refuses_a_driver_path_that_is_not_utf8() {
        use std::os::unix::ffi::OsStrExt as _;
        let scratch = dx_test_scratch::tempdir("dx-ide-go-bytes-");
        let root = scratch.path();
        std::fs::write(root.join("main.go"), "").expect("go");
        let mut runner = fake(root);
        runner.lib = root
            .join(OsStr::from_bytes(b"st\xffore"))
            .join("gopackagesdriver");
        let report = refresh(root, &runner).expect("refresh");
        assert_eq!(report.failed.len(), 1, "{report:?}");
        assert!(!root.join(".cache/dx/ide/go/gopackagesdriver").exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn python_keeps_package_names_that_are_not_utf8() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-bytes-");
        let root = scratch.path();
        std::fs::write(root.join("main.py"), "").expect("py");
        std::fs::write(
            root.join(python::lock_name()),
            "[[package]]\nname = \"requests\"\nsource = { registry = \"x\" }\n",
        )
        .expect("lock");
        let site = root.join("store/requests.install/lib/python3.12/site-packages");
        std::fs::create_dir_all(&site).expect("site");
        let module =
            dx_test_scratch::create_non_utf8(&site, "m", "od.py", |path| std::fs::write(path, ""))
                .expect("module");
        let odd = module.file_name().expect("module name");
        let interpreter = root.join("store").join("python3");
        std::fs::write(&interpreter, "").expect("interpreter");
        let runner = Fake {
            aquery: String::new(),
            calls: Cell::new(0),
            groups: vec![root.join("store/requests.install")],
            lib: interpreter,
        };
        let report = refresh(root, &runner).expect("refresh");
        assert_eq!(report.failed, []);
        let linked = root.join(".cache/dx/ide/python/site-packages");
        assert!(linked.join(odd).exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_changed_python_lock_runs_the_refresh_again() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-lock-");
        let root = scratch.path();
        std::fs::write(root.join("main.py"), "").expect("py");
        std::fs::write(root.join(python::lock_name()), "version = 1\n").expect("lock");
        let interpreter = root.join("store").join("python3");
        std::fs::create_dir_all(root.join("store")).expect("store");
        std::fs::write(&interpreter, "").expect("interpreter");
        let runner = Fake {
            aquery: String::new(),
            calls: Cell::new(0),
            groups: Vec::new(),
            lib: interpreter,
        };
        assert!(refresh(root, &runner).expect("first").ran);
        assert!(!refresh(root, &runner).expect("second").ran);
        std::fs::write(root.join(python::lock_name()), "version = 2\n").expect("lock");
        assert!(refresh(root, &runner).expect("third").ran);
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn rust_analyzer_copies_the_launchers_and_a_rerun_is_a_no_op() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = dx_test_scratch::tempdir("dx-ide-rust-");
        let root = scratch.path();
        std::fs::write(root.join("lib.rs"), "").expect("rs");
        let store = root.join("store");
        std::fs::create_dir_all(&store).expect("store");
        let flycheck = store.join("flycheck");
        let discover = store.join("discover_bazel_rust_project");
        std::fs::write(&flycheck, "fly").expect("flycheck");
        std::fs::write(&discover, "disc").expect("discover");
        std::fs::create_dir_all(root.join(".cache/dx/ide/rust")).expect("base");
        std::fs::write(root.join(".cache/dx/ide/rust/keep"), "").expect("keep");
        let runner = RustRunner {
            files: vec![flycheck, discover],
        };
        let first = refresh(root, &runner).expect("first");
        assert_eq!(first.failed, []);
        let dir = root.join(".cache/dx/ide/rust_analyzer");
        for (name, text) in [(FLYCHECK_FILE, "fly"), (DISCOVER_FILE, "disc")] {
            let path = dir.join(name);
            let meta = std::fs::symlink_metadata(&path).expect("meta");
            assert!(!meta.file_type().is_symlink(), "{name}");
            assert_eq!(meta.permissions().mode() & 0o111, 0o111, "{name}");
            assert_eq!(std::fs::read_to_string(&path).expect("read"), text);
        }
        assert_eq!(
            std::fs::read_to_string(dir.join("user_config.json")).expect("config"),
            "{\"clippy\": true}\n"
        );
        assert!(root.join(".cache/dx/ide/rust/keep").exists());
        assert!(!refresh(root, &runner).expect("second").ran);
        scratch.close().expect("cleanup");
    }
}
