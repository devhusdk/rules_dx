extern crate alloc;

mod cc;
mod dotnet;
mod eslint;
mod go;
mod jdk;
mod link;
mod python;
mod rust_analyzer;
mod tools;
mod typescript;

use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use dx_atomic_fs::EntryKind;
use dx_atomic_fs::path_io::{if_exists, read_reason};
use dx_error::{DxError, Location};
use dx_path::state::{BIN, CONFIG, LOCAL_DIR};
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
    &eslint::PLUGIN,
    &go::PLUGIN,
    &rust_analyzer::PLUGIN,
    &tools::BIOME_PLUGIN,
    &tools::CLANGD_PLUGIN,
    &tools::NODE_PLUGIN,
    &tools::RUFF_PLUGIN,
    &tools::SHELLCHECK_PLUGIN,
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
pub enum Gate {
    Languages(&'static [&'static str]),
    Selected(&'static str),
    Tool {
        id: &'static str,
        languages: &'static [&'static str],
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Needs {
    Bin(Gate),
    Languages(&'static [&'static str]),
    Tool {
        id: &'static str,
        languages: &'static [&'static str],
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Plugin {
    pub commands: &'static [(&'static str, &'static str)],
    pub name: &'static str,
    pub needs: Needs,
    pub outputs: &'static [&'static str],
    pub targets: &'static [&'static str],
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
            .chain(
                self.targets
                    .iter()
                    .map(|target| Ok(dx_families::repo_relative(target))),
            )
            .collect()
    }

    fn dir(&self) -> String {
        match self.needs {
            Needs::Bin(_) => format!("{LOCAL_DIR}/{BIN}"),
            Needs::Languages(_) => format!("{IDE_DIR}/{}", self.name),
            Needs::Tool { id, .. } => format!("{LOCAL_DIR}/{CONFIG}/{id}"),
        }
    }

    fn is_needed(&self, languages: &BTreeSet<&str>, tools: &BTreeSet<String>) -> bool {
        let any = |own: &[&str]| own.iter().any(|language| languages.contains(language));
        match self.needs {
            Needs::Bin(Gate::Languages(own)) | Needs::Languages(own) => any(own),
            Needs::Bin(Gate::Selected(id)) => tools.contains(id),
            Needs::Bin(Gate::Tool { id, languages: own }) | Needs::Tool { id, languages: own } => {
                tools.contains(id) && any(own)
            }
        }
    }
}

pub trait Runner {
    fn aquery(&self, expr: &str, universe: &[String]) -> Result<String, DxError>;
    fn build(&self, labels: &[String]) -> Result<Vec<PathBuf>, DxError>;
    fn build_label(&self, label: &str) -> Result<Vec<PathBuf>, DxError>;
    fn execution_root(&self) -> Result<PathBuf, DxError>;
    fn query(&self, expr: &str) -> Result<Vec<String>, DxError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failed {
    Keep,
    Retry,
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
    missing: Vec<String>,
    ok: Vec<String>,
}

#[inline]
pub fn refresh(
    workspace: &Path,
    languages: &BTreeSet<&str>,
    tools: &BTreeSet<String>,
    runner: &dyn Runner,
    failed: Failed,
    announce: &dyn Fn(&[&str]),
) -> Result<Report, DxError> {
    refresh_with(
        workspace, languages, tools, runner, failed, announce, PLUGINS,
    )
}

fn refresh_with(
    workspace: &Path,
    languages: &BTreeSet<&str>,
    tools: &BTreeSet<String>,
    runner: &dyn Runner,
    failed: Failed,
    announce: &dyn Fn(&[&str]),
    plugins: &[&Plugin],
) -> Result<Report, DxError> {
    let active: Vec<&Plugin> = plugins
        .iter()
        .copied()
        .filter(|plugin| plugin.is_needed(languages, tools))
        .collect();
    let digest = inputs_digest(workspace, &active)?;
    let state_path = workspace.join(STATE_FILE);
    if let Some(old) = read_state(&state_path) {
        let settled = failed == Failed::Keep || (old.errors.is_empty() && old.missing.is_empty());
        if old.digest == digest && settled && old.missing == missing_of(workspace, &active) {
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
        let names: Vec<&str> = active.iter().map(|plugin| plugin.name).collect();
        announce(&names);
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
                let dir = workspace.join(plugin.dir());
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
    write_state(
        &state_path,
        &digest,
        &results,
        &missing_of(workspace, &active),
    )?;
    Ok(report)
}

fn inputs_digest(workspace: &Path, active: &[&Plugin]) -> Result<String, DxError> {
    let mut bytes = Vec::new();
    let python_active = active
        .iter()
        .any(|plugin| plugin.name == python::PLUGIN.name);
    let mut files = BTreeSet::from(["MODULE.bazel".to_owned(), "MODULE.bazel.lock".to_owned()]);
    if python_active {
        let folders = python::folder_hubs(workspace).unwrap_or_default();
        files.extend(
            iter::once(python::root_hub())
                .chain(folders)
                .map(|hub| hub.lock),
        );
    }
    for file in &files {
        bytes.extend_from_slice(file.as_bytes());
        bytes.push(0);
        let path = workspace.join(file);
        let content = if_exists(std::fs::read(&path)).map_err(|error| {
            DxError::from_io(
                format!("cannot read {file}: {}", read_reason(&path, &error)),
                &error,
            )
            .with_location(Some(Location::new(file)))
        })?;
        bytes.extend(content.unwrap_or_default());
        bytes.push(0);
    }
    for plugin in active {
        bytes.extend_from_slice(plugin.name.as_bytes());
        bytes.push(0);
    }
    Ok(dx_digest::sha256_hex(&bytes))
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
    let missing = value
        .get("missing")?
        .as_array()?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect();
    Some(State {
        digest,
        errors,
        missing,
        ok,
    })
}

fn write_state(
    path: &Path,
    digest: &str,
    results: &BTreeMap<String, String>,
    missing: &[String],
) -> Result<(), DxError> {
    let state = serde_json::json!({ "digest": digest, "missing": missing, "plugins": results });
    let mut text =
        serde_json::to_string_pretty(&state).map_err(|error| DxError::infra(error.to_string()))?;
    text.push('\n');
    dx_atomic_fs::write_dx_file(path, text.as_bytes())
        .map_err(|error| DxError::from_io(format!("writing {STATE_FILE}: {error}"), &error))
}

fn remove_stale(workspace: &Path, all: &[&Plugin], active: &[&Plugin]) {
    for plugin in all {
        if active.iter().any(|item| item.name == plugin.name) {
            continue;
        }
        let dir = workspace.join(plugin.dir());
        match plugin.needs {
            Needs::Languages(_) => dx_atomic_fs::discard_dir(dir),
            Needs::Bin(_) => discard_links(&dir, plugin.outputs),
            Needs::Tool { .. } => {}
        }
    }
}

fn discard_links(dir: &Path, names: &[&str]) {
    for link in names
        .iter()
        .flat_map(|name| [(*name).to_owned(), format!("{name}.exe")])
    {
        let _absent = std::fs::remove_file(dir.join(link));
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
    let dir = plugin.dir();
    plugin
        .outputs
        .iter()
        .map(|output| format!("{dir}/{output}"))
        .filter(|path| !is_complete(&workspace.join(path)))
        .collect()
}

fn missing_of(workspace: &Path, plugins: &[&Plugin]) -> Vec<String> {
    plugins
        .iter()
        .flat_map(|plugin| missing_outputs_of(workspace, plugin))
        .collect()
}

fn is_complete(path: &Path) -> bool {
    match dx_atomic_fs::classify(path) {
        Ok(EntryKind::Directory) => std::fs::read_dir(path).is_ok_and(|mut entries| {
            entries.all(|entry| entry.is_ok_and(|entry| is_complete(&entry.path())))
        }),
        Ok(_) => std::fs::metadata(path).is_ok(),
        Err(_) => false,
    }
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
    use core::cell::{Cell, RefCell};
    use dx_path::state::NODE_MODULES;

    const AQUERY: &str = r#"{"targets":[{"id":1,"label":"//:a"}],"actions":[{"mnemonic":"CppCompile","arguments":["clang","-c","a.cc"],"targetId":1}]}"#;

    type Groups = BTreeMap<&'static str, Result<Vec<PathBuf>, &'static str>>;

    struct Fake {
        aquery: String,
        calls: Cell<usize>,
        groups: Groups,
        lib: PathBuf,
        more: Vec<PathBuf>,
        queries: RefCell<Vec<String>>,
    }

    impl Runner for Fake {
        fn aquery(&self, _expr: &str, universe: &[String]) -> Result<String, DxError> {
            for (label, built) in &self.groups {
                if let Err(message) = built
                    && !universe.contains(&format!("-{label}"))
                {
                    return Err(DxError::failure(*message));
                }
            }
            Ok(self.aquery.clone())
        }

        fn build(&self, _labels: &[String]) -> Result<Vec<PathBuf>, DxError> {
            self.calls.set(self.calls.get() + 1);
            let mut files = vec![
                self.lib.join("clangd"),
                self.lib.join("identity.cc_identity.json"),
                self.lib.join("identity_exec.cc_identity.json"),
                self.lib.clone(),
            ];
            files.extend_from_slice(&self.more);
            Ok(files)
        }

        fn build_label(&self, label: &str) -> Result<Vec<PathBuf>, DxError> {
            self.groups[label].clone().map_err(DxError::failure)
        }

        fn execution_root(&self) -> Result<PathBuf, DxError> {
            Ok(self.lib.clone())
        }

        fn query(&self, expr: &str) -> Result<Vec<String>, DxError> {
            self.queries.borrow_mut().push(expr.to_owned());
            Ok(self.groups.keys().map(|&label| label.to_owned()).collect())
        }
    }

    #[cfg(unix)]
    struct RustRunner {
        files: Vec<PathBuf>,
    }

    #[cfg(unix)]
    impl Runner for RustRunner {
        fn aquery(&self, _expr: &str, _universe: &[String]) -> Result<String, DxError> {
            Ok(String::new())
        }

        fn build(&self, _labels: &[String]) -> Result<Vec<PathBuf>, DxError> {
            Ok(self.files.clone())
        }

        fn build_label(&self, _label: &str) -> Result<Vec<PathBuf>, DxError> {
            Ok(Vec::new())
        }

        fn execution_root(&self) -> Result<PathBuf, DxError> {
            Ok(PathBuf::new())
        }

        fn query(&self, _expr: &str) -> Result<Vec<String>, DxError> {
            Ok(Vec::new())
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
            groups: Groups::new(),
            lib,
            more: Vec::new(),
            queries: RefCell::default(),
        }
    }

    fn refresh(root: &Path, languages: &[&str], runner: &dyn Runner) -> Result<Report, DxError> {
        refresh_with(root, languages, runner, PLUGINS)
    }

    fn refresh_after_build(
        root: &Path,
        languages: &[&str],
        runner: &dyn Runner,
    ) -> (Report, Vec<String>) {
        refresh_after_build_with(root, languages, &[], runner)
    }

    fn refresh_after_build_with(
        root: &Path,
        languages: &[&str],
        tools: &[&str],
        runner: &dyn Runner,
    ) -> (Report, Vec<String>) {
        let tools = tools.iter().map(|&tool| tool.to_owned()).collect();
        let announced = RefCell::new(Vec::new());
        let report = super::refresh(
            root,
            &languages.iter().copied().collect(),
            &tools,
            runner,
            Failed::Keep,
            &|plugins| announced.borrow_mut().push(plugins.join(" ")),
        )
        .expect("refresh");
        (report, announced.into_inner())
    }

    fn install(root: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let install = root.join("store").join(name);
        for &(path, text) in files {
            let rel = format!("lib/python3.12/site-packages/{path}");
            dx_test_scratch::write_file(&install, &rel, text);
        }
        install
    }

    fn python_tree(root: &Path, groups: Groups) -> Fake {
        dx_test_scratch::write_file(
            root,
            python::lock_name(),
            "version = 1\n[[package]]\nname = \"requests\"\nversion = \"2\"\nsource = { registry = \"x\" }\n",
        );
        dx_test_scratch::write_file(root, "store/python3", "");
        Fake {
            aquery: String::new(),
            calls: Cell::new(0),
            groups,
            lib: root.join("store/python3"),
            more: Vec::new(),
            queries: RefCell::default(),
        }
    }

    fn refresh_with(
        root: &Path,
        languages: &[&str],
        runner: &dyn Runner,
        plugins: &[&Plugin],
    ) -> Result<Report, DxError> {
        super::refresh_with(
            root,
            &languages.iter().copied().collect(),
            &BTreeSet::new(),
            runner,
            Failed::Retry,
            &|_plugins| {},
            plugins,
        )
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
    fn selected_tools_are_linked_into_the_bin_dir_and_dropped_ones_leave_it() {
        let scratch = dx_test_scratch::tempdir("dx-ide-bin-");
        let root = scratch.path();
        let mut runner = fake(root);
        for tool in ["biome", "node", "ruff", "shellcheck"] {
            dx_test_scratch::write_file(root, &format!("store/tools/{tool}"), tool);
            runner.more.push(root.join("store/tools").join(tool));
        }
        let bin = root.join(".cache/dx/bin");
        let with_languages = |languages: &[&str], tools: &[&str]| {
            let mut report = refresh_after_build_with(root, languages, tools, &runner).0;
            report
                .failed
                .retain(|(name, _)| *name != "eslint" && *name != "python");
            report
        };
        let with = |tools: &[&str]| with_languages(&["javascript", "python"], tools);
        assert_eq!(with_languages(&[], &["biome", "eslint", "ruff"]).failed, []);
        for link in ["biome", "node", "ruff"] {
            assert!(!bin.join(link).exists(), "{link} without rules");
        }
        assert_eq!(with(&["eslint", "ruff", "shellcheck"]).failed, []);
        for (link, tool) in [
            ("node", "node"),
            ("ruff", "ruff"),
            ("shellcheck", "shellcheck"),
        ] {
            assert_eq!(std::fs::read_to_string(bin.join(link)).expect("link"), tool);
        }
        assert!(!bin.join("biome").exists());
        assert!(!with(&["eslint", "ruff", "shellcheck"]).ran);
        std::fs::remove_file(bin.join("ruff")).expect("delete");
        assert_eq!(missing_outputs(root), [".cache/dx/bin/ruff"]);
        assert!(with(&["eslint", "ruff", "shellcheck"]).ran);
        assert!(bin.join("ruff").exists());
        assert_eq!(with(&["shellcheck"]).failed, []);
        assert!(!bin.join("node").exists());
        assert!(!bin.join("ruff").exists());
        assert!(bin.join("shellcheck").exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_c_workspace_gets_clangd_in_the_bin_dir() {
        let scratch = dx_test_scratch::tempdir("dx-ide-bin-cc-");
        let root = scratch.path();
        let runner = cc_runner(root);
        dx_test_scratch::write_file(&runner.lib, "clangd", "clangd");
        assert_eq!(refresh(root, &["cc"], &runner).expect("cc").failed, []);
        assert_eq!(
            std::fs::read_to_string(root.join(".cache/dx/bin/clangd")).expect("link"),
            "clangd"
        );
        let _unused = refresh(root, &[], &runner).expect("no cc");
        assert!(!root.join(".cache/dx/bin/clangd").exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn cc_writes_the_database_and_links_clangd_once() {
        let scratch = dx_test_scratch::tempdir("dx-ide-cc-");
        let root = scratch.path();
        let runner = cc_runner(root);
        let _unused = refresh(root, &[], &runner).expect("no cc");
        assert!(!root.join(".cache/dx/ide/cc").exists());
        let first = refresh(root, &["cc"], &runner).expect("first");
        assert_eq!(first.failed, []);
        assert!(first.ran);
        let text = std::fs::read_to_string(root.join(".cache/dx/ide/cc/compile_commands.json"))
            .expect("database");
        assert!(text.contains("a.cc"), "{text}");
        assert!(root.join(".cache/dx/ide/cc/clangd").exists());
        assert!(!refresh(root, &["cc"], &runner).expect("second").ran);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn cc_database_leaves_layering_to_the_compile() {
        let scratch = dx_test_scratch::tempdir("dx-ide-cc-layering-");
        let root = scratch.path();
        let mut runner = cc_runner(root);
        runner.aquery = r#"{"targets":[{"id":1,"label":"//:a"}],"actions":[{"mnemonic":"CppCompile","arguments":["clang","-DX=1","-fmodules-strict-decluse","-fmodule-name=//:a","-fmodule-map-file=bazel-out/k8/bin/a.cppmap","-c","a.cc"],"targetId":1}]}"#.to_owned();
        assert_eq!(refresh(root, &["cc"], &runner).expect("refresh").failed, []);
        let text = std::fs::read_to_string(root.join(".cache/dx/ide/cc/compile_commands.json"))
            .expect("database");
        let entries: Vec<cc_context::Entry> = serde_json::from_str(&text).expect("json");
        let arguments: Vec<Vec<String>> =
            entries.into_iter().map(|entry| entry.arguments).collect();
        assert_eq!(arguments, [["clang", "-DX=1", "-c", "a.cc"]]);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn cc_database_leaves_out_a_test_suite_that_bazel_cannot_analyse() {
        let scratch = dx_test_scratch::tempdir("dx-ide-cc-suite-");
        let root = scratch.path();
        let mut runner = cc_runner(root);
        runner.groups = Groups::from([(
            "//app:suite",
            Err("target '//lib:private_test' is not visible from target '//app:suite'"),
        )]);
        assert_eq!(refresh(root, &["cc"], &runner).expect("refresh").failed, []);
        assert!(
            root.join(".cache/dx/ide/cc/compile_commands.json")
                .is_file()
        );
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
        runner.aquery = "not json".to_owned();
        let report = refresh(root, &["cc", "typescript"], &runner).expect("refresh");
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, "cc");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn second_run_skips_bazel_and_a_new_module_runs_it_again() {
        let scratch = dx_test_scratch::tempdir("dx-ide-skip-");
        let root = scratch.path();
        std::fs::write(root.join("MODULE.bazel"), "1").expect("module");
        let runner = fake(root);
        let first = refresh(root, &["typescript"], &runner).expect("first");
        assert_eq!(first.failed, []);
        assert!(first.ran);
        assert!(!refresh(root, &["typescript"], &runner).expect("second").ran);
        assert_eq!(runner.calls.get(), 1);
        std::fs::write(root.join("MODULE.bazel"), "2").expect("module");
        let _unused = refresh(root, &["typescript"], &runner).expect("third");
        assert_eq!(runner.calls.get(), 2);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn an_input_it_cannot_read_stops_the_refresh() {
        let scratch = dx_test_scratch::tempdir("dx-ide-unreadable-");
        let root = scratch.path();
        std::fs::create_dir_all(root.join("MODULE.bazel")).expect("folder");
        let runner = fake(root);
        let error = refresh(root, &["typescript"], &runner).expect_err("unreadable input");
        assert_eq!(
            error.location().map(Location::file),
            Some("MODULE.bazel"),
            "{error}"
        );
        assert!(
            error.message().contains("rename or remove the folder"),
            "{error}"
        );
        assert_eq!(runner.calls.get(), 0);
    }

    #[test]
    fn a_failing_plugin_is_recorded_and_the_others_still_write() {
        let scratch = dx_test_scratch::tempdir("dx-ide-fail-");
        let root = scratch.path();
        let runner = fake(root);
        let bad = Plugin {
            commands: &[],
            targets: &[],
            needs: Needs::Languages(&["bad"]),
            name: "bad",
            outputs: &[],
            write: fail,
        };
        let report = refresh_with(
            root,
            &["typescript", "bad"],
            &runner,
            &[&bad, &typescript::PLUGIN],
        )
        .expect("ok");
        assert_eq!(report.failed, [("bad".to_owned(), "boom".to_owned())]);
        assert_eq!(
            failed_plugins(root),
            Some(vec![("bad".to_owned(), "boom".to_owned())])
        );
        assert!(root.join(".cache/dx/ide/typescript/lib").exists());
        assert!(
            refresh_with(
                root,
                &["typescript", "bad"],
                &runner,
                &[&bad, &typescript::PLUGIN]
            )
            .expect("retry")
            .ran
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_deleted_output_reruns_the_refresh_and_is_reported() {
        let scratch = dx_test_scratch::tempdir("dx-ide-missing-");
        let root = scratch.path();
        let runner = fake(root);
        let _unused = refresh(root, &["typescript"], &runner).expect("first");
        assert_eq!(missing_outputs(root), Vec::<String>::new());
        dx_test_scratch::remove_directory_link(&root.join(".cache/dx/ide/typescript/lib"))
            .expect("delete");
        assert_eq!(missing_outputs(root), [".cache/dx/ide/typescript/lib"]);
        assert!(refresh(root, &["typescript"], &runner).expect("second").ran);
        assert_eq!(missing_outputs(root), Vec::<String>::new());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn typescript_needs_its_language_and_stale_dirs_go() {
        let scratch = dx_test_scratch::tempdir("dx-ide-ts-");
        let root = scratch.path();
        let runner = fake(root);
        std::fs::create_dir_all(root.join(".cache/dx/ide/typescript")).expect("stale");
        std::fs::create_dir_all(root.join(".cache/dx/ide/rust")).expect("rust");
        let _unused1 = refresh(root, &[], &runner).expect("empty tree");
        assert!(!root.join(".cache/dx/ide/typescript").exists());
        assert!(root.join(".cache/dx/ide/rust").exists());
        assert_eq!(runner.calls.get(), 0);
        let _unused2 = refresh(root, &["typescript"], &runner).expect("with ts");
        assert_eq!(runner.calls.get(), 1);
        assert_eq!(
            std::fs::read_link(root.join(".cache/dx/ide/typescript/lib")).expect("link"),
            runner.lib.join("lib")
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn eslint_packages_go_next_to_the_base_only_when_eslint_runs_on_a_language_it_lints() {
        let scratch = dx_test_scratch::tempdir("dx-ide-eslint-");
        let root = scratch.path();
        let modules = root.join("store").join(NODE_MODULES);
        let mut runner = fake(root);
        runner.lib = modules.join("eslint");
        std::fs::create_dir_all(&runner.lib).expect("package");
        dx_test_scratch::write_file(root, "store/tools/node", "");
        dx_test_scratch::write_file(root, "store/tools/biome", "");
        runner.more = vec![
            root.join("store/tools/node"),
            root.join("store/tools/biome"),
        ];
        let with =
            |tools: &[&str]| refresh_after_build_with(root, &["javascript"], tools, &runner).0;
        assert_eq!(with(&["biome"]).failed, []);
        let (unlinted, announced) =
            refresh_after_build_with(root, &["starlark"], &["eslint"], &runner);
        assert_eq!(unlinted.failed, []);
        assert!(announced.is_empty(), "{announced:?}");
        assert!(!root.join(".cache/dx/config").exists());
        assert_eq!(with(&["biome", "eslint"]).failed, []);
        let link = root.join(".cache/dx/config/eslint/node_modules");
        assert_eq!(std::fs::read_link(&link).expect("link"), modules);
        assert!(!with(&["biome", "eslint"]).ran);
        dx_test_scratch::remove_directory_link(&link).expect("delete");
        assert_eq!(
            missing_outputs(root),
            [".cache/dx/config/eslint/node_modules"]
        );
        assert!(with(&["biome", "eslint"]).ran);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn eslint_and_python_links_live_side_by_side_and_each_one_reruns_the_refresh() {
        let scratch = dx_test_scratch::tempdir("dx-ide-eslint-py-");
        let root = scratch.path();
        let wheel = install(root, "requests", &[("requests/__init__.py", "")]);
        dx_test_scratch::write_file(root, "store/node_modules/eslint/package.json", "{}");
        dx_test_scratch::write_file(root, "store/tools/node", "");
        let mut runner = python_tree(root, Groups::from([("//:default", Ok(vec![wheel]))]));
        runner.more = vec![
            root.join("store").join(NODE_MODULES).join("eslint"),
            root.join("store/tools/node"),
        ];
        let module = root.join(".cache/dx/ide/python/site-packages/requests/__init__.py");
        let package = root.join(".cache/dx/config/eslint/node_modules/eslint/package.json");
        let refreshed = |tools: &[&str]| {
            let (report, announced) =
                refresh_after_build_with(root, &["javascript", "python"], tools, &runner);
            assert_eq!(report.failed, []);
            assert!(module.exists());
            announced
        };
        assert_eq!(refreshed(&[]), ["python"]);
        assert!(!package.exists());
        assert_eq!(refreshed(&["eslint"]), ["python eslint node"]);
        assert!(package.exists());
        assert_eq!(refreshed(&["eslint"]), Vec::<String>::new());
        dx_test_scratch::remove_directory_link(package.ancestors().nth(2).expect("link"))
            .expect("delete");
        assert_eq!(refreshed(&["eslint"]), ["python eslint node"]);
        assert!(package.exists());
        std::fs::remove_dir_all(root.join(".cache/dx/ide/python/site-packages")).expect("delete");
        assert_eq!(refreshed(&["eslint"]), ["python eslint node"]);
        assert_eq!(refreshed(&["eslint"]), Vec::<String>::new());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn python_links_the_interpreter_and_a_rerun_is_a_no_op() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-");
        let root = scratch.path();
        let interpreter = root.join("store").join("python3");
        std::fs::create_dir_all(root.join("store")).expect("store");
        std::fs::write(&interpreter, "interpreter").expect("interpreter");
        let runner = Fake {
            aquery: String::new(),
            calls: Cell::new(0),
            groups: Groups::new(),
            lib: interpreter,
            more: Vec::new(),
            queries: RefCell::default(),
        };
        assert!(refresh(root, &["python"], &runner).expect("first").ran);
        assert_eq!(
            std::fs::read_to_string(root.join(".cache/dx/ide/python/python")).expect("linked"),
            "interpreter"
        );
        assert!(!refresh(root, &["python"], &runner).expect("second").ran);
        assert_eq!(runner.calls.get(), 1);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn python_links_the_locked_packages_so_they_import() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-site-");
        let root = scratch.path();
        std::fs::write(
            root.join(python::lock_name()),
            "version = 1\n[[package]]\nname = \"requests\"\nversion = \"2\"\nsource = { registry = \"x\" }\n",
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
            groups: Groups::from([("//:group", Ok(vec![install]))]),
            lib: interpreter,
            more: Vec::new(),
            queries: RefCell::default(),
        };
        let report = refresh(root, &["python"], &runner).expect("refresh");
        assert_eq!(report.failed, []);
        let linked = root.join(".cache/dx/ide/python/site-packages");
        assert!(linked.join("requests/__init__.py").exists());
        scratch.close().expect("cleanup");
    }

    fn uv_projects(dirs: &[&str]) -> String {
        dirs.iter()
            .map(|dir| {
                format!(
                    "uv = use_extension(\"@rules_dx//python:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi_{dir}\", lock = \"//{dir}:uv.lock\", pyproject = \"//{dir}:pyproject.toml\")\nuse_repo(uv, \"pypi_{dir}\")\n"
                )
            })
            .collect::<Vec<_>>()
            .concat()
    }

    #[test]
    fn python_links_the_packages_of_folders_with_their_own_lock() {
        const LOCKED: &str = "version = 1\n[[package]]\nname = \"idna\"\nversion = \"3\"\nsource = { registry = \"x\" }\n";
        let scratch = dx_test_scratch::tempdir("dx-ide-py-folders-");
        let root = scratch.path();
        let shared = install(root, "shared", &[("requests/__init__.py", "root")]);
        let folder = install(
            root,
            "folder",
            &[("requests/__init__.py", "one"), ("idna/__init__.py", "")],
        );
        let runner = python_tree(
            root,
            Groups::from([
                ("@pypi_one//:all", Ok(vec![folder])),
                ("@pypi//:all", Ok(vec![shared])),
            ]),
        );
        dx_test_scratch::write_file(root, "MODULE.bazel", &uv_projects(&["one", "empty"]));
        dx_test_scratch::write_file(root, "one/uv.lock", LOCKED);
        dx_test_scratch::write_file(root, "empty/uv.lock", "version = 1\n");

        assert_eq!(
            refresh(root, &["python"], &runner).expect("first").failed,
            []
        );
        assert_eq!(
            runner.queries.take(),
            ["labels(srcs, @pypi//:install_dirs + @pypi_one//:install_dirs)"]
        );
        let linked = root.join(".cache/dx/ide/python/site-packages");
        assert!(linked.join("idna/__init__.py").exists());
        assert_eq!(
            std::fs::read_to_string(linked.join("requests/__init__.py")).expect("requests"),
            "root"
        );

        assert!(!refresh(root, &["python"], &runner).expect("same").ran);
        dx_test_scratch::write_file(root, "empty/uv.lock", LOCKED);
        assert!(refresh(root, &["python"], &runner).expect("changed").ran);
        assert_eq!(
            runner.queries.take(),
            [
                "labels(srcs, @pypi//:install_dirs + @pypi_empty//:install_dirs + @pypi_one//:install_dirs)"
            ]
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_group_that_fails_keeps_its_old_links_and_is_not_built_again_until_asked() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-groups-");
        let root = scratch.path();
        let old = install(root, "old", &[("old/__init__.py", "")]);
        let dev = install(root, "dev", &[("dev/__init__.py", "")]);
        let new = install(root, "new", &[("new/__init__.py", "")]);
        let mut runner = python_tree(
            root,
            Groups::from([("//:default", Ok(vec![old])), ("//:dev", Ok(vec![dev]))]),
        );
        let (first, announced) = refresh_after_build(root, &["python"], &runner);
        assert_eq!(first.failed, []);
        assert_eq!(announced, ["python"]);

        dx_test_scratch::write_file(root, "MODULE.bazel", "2");
        runner.groups = Groups::from([
            ("//:default", Ok(vec![new])),
            ("//:dev", Err("no wheel fits")),
            ("//:lint", Err("no wheel fits")),
        ]);
        let (second, _) = refresh_after_build(root, &["python"], &runner);
        assert_eq!(second.failed.len(), 1, "{second:?}");
        let message = &second.failed[0].1;
        for part in ["//:dev: ", "//:lint: ", "no wheel fits"] {
            assert!(message.contains(part), "{message}");
        }
        let linked = root.join(".cache/dx/ide/python/site-packages");
        for (package, present) in [("new", true), ("dev", true), ("old", false)] {
            let module = linked.join(package).join("__init__.py");
            assert_eq!(module.exists(), present, "{package}");
        }

        let (third, silent) = refresh_after_build(root, &["python"], &runner);
        assert_eq!(third, Report::default());
        assert_eq!(silent, Vec::<String>::new());
        assert_eq!(failed_plugins(root).expect("state").len(), 1);
        assert_eq!(
            refresh(root, &["python"], &runner)
                .expect("asked")
                .failed
                .len(),
            1
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn packages_that_share_a_directory_name_import_as_python_would() {
        let pkgutil = "__path__ = __import__('pkgutil').extend_path(__path__, __name__)\n";
        let cases = [
            ("no __init__.py", None, None, true),
            ("pkgutil", Some(pkgutil), Some(pkgutil), true),
            ("one of the two is a package", None, Some("x = 1\n"), false),
        ];
        for (case, one_init, two_init, joined) in cases {
            let scratch = dx_test_scratch::tempdir("dx-ide-py-namespace-");
            let root = scratch.path();
            let tree = |name: &str, module: &'static str, init: Option<&str>| {
                let made = install(root, name, &[(module, "")]);
                if let Some(text) = init {
                    let _same = install(root, name, &[("google/__init__.py", text)]);
                }
                made
            };
            let one = tree("one", "google/cloud/storage/__init__.py", one_init);
            let two = tree("two", "google/cloud/vision/__init__.py", two_init);
            let runner = python_tree(
                root,
                Groups::from([
                    ("//:a", Ok(vec![one.clone(), one])),
                    ("//:b", Ok(vec![two])),
                ]),
            );
            assert_eq!(
                refresh(root, &["python"], &runner).expect("refresh").failed,
                [],
                "{case}"
            );
            let cloud = root.join(".cache/dx/ide/python/site-packages/google/cloud");
            assert_eq!(cloud.join("storage/__init__.py").exists(), joined, "{case}");
            assert!(cloud.join("vision/__init__.py").exists(), "{case}");
            assert_eq!(missing_outputs(root), Vec::<String>::new(), "{case}");
            scratch.close().expect("cleanup");
        }
    }

    #[test]
    fn a_link_to_a_file_that_is_gone_reruns_the_refresh_once() {
        let scratch = dx_test_scratch::tempdir("dx-ide-dangling-");
        let root = scratch.path();
        let make = |name| install(root, name, &[("google/api/__init__.py", "")]);
        let other = install(root, "other", &[("google/rpc/__init__.py", "")]);
        let runner = python_tree(
            root,
            Groups::from([
                ("//:a", Ok(vec![make("requests"), other])),
                ("//:bad", Err("no wheel fits")),
            ]),
        );
        assert!(refresh_after_build(root, &["python"], &runner).0.ran);
        assert!(!refresh_after_build(root, &["python"], &runner).0.ran);
        std::fs::remove_dir_all(root.join("store/requests")).expect("clean");
        let _made = make("again");
        assert!(refresh_after_build(root, &["python"], &runner).0.ran);
        assert!(!refresh_after_build(root, &["python"], &runner).0.ran);

        let ts = scratch.path().join("ts");
        let typescript = fake(&ts);
        assert!(refresh_after_build(&ts, &["typescript"], &typescript).0.ran);
        std::fs::remove_dir_all(typescript.lib.join("lib")).expect("clean");
        assert_eq!(missing_outputs(&ts), [".cache/dx/ide/typescript/lib"]);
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
        let _unused = refresh(root, &[], &runner).expect("no java");
        assert!(!root.join(".cache/dx/ide/jdk").exists());
        let first = refresh(root, &["kotlin"], &runner).expect("first");
        assert_eq!(first.failed, []);
        assert_eq!(
            std::fs::read_link(root.join(".cache/dx/ide/jdk/home")).expect("link"),
            home
        );
        assert!(!refresh(root, &["kotlin"], &runner).expect("second").ran);
        std::fs::remove_dir_all(root.join(".cache/dx/ide")).expect("rm ide");
        assert_eq!(
            refresh(root, &["kotlin", "scala"], &runner)
                .expect("scala")
                .failed,
            []
        );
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
        let _unused = refresh(root, &[], &runner).expect("no dotnet");
        assert!(!root.join(".cache/dx/ide/dotnet").exists());
        let first = refresh(root, &["csharp"], &runner).expect("first");
        assert_eq!(first.failed, []);
        assert_eq!(
            std::fs::read_link(root.join(".cache/dx/ide/dotnet/root")).expect("link"),
            sdk
        );
        assert!(!refresh(root, &["csharp"], &runner).expect("second").ran);
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn go_writes_an_executable_driver_wrapper_and_a_rerun_is_a_no_op() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = dx_test_scratch::tempdir("dx-ide-go-");
        let root = scratch.path();
        let mut runner = fake(root);
        runner.lib = root.join("store").join("gopackagesdriver");
        let first = refresh(root, &["go"], &runner).expect("first");
        assert_eq!(first.failed, []);
        let path = root.join(".cache/dx/ide/go/gopackagesdriver");
        let text = std::fs::read_to_string(&path).expect("wrapper");
        assert!(text.contains("BUILD_WORKSPACE_DIRECTORY="), "{text}");
        assert!(text.contains("store/gopackagesdriver"), "{text}");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o111, 0o111);
        assert!(!refresh(root, &["go"], &runner).expect("second").ran);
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
        let driver = root.join("store").join("gopackagesdriver.exe");
        std::fs::write(&driver, "").expect("driver");
        let mut runner = fake(&root);
        runner.lib = driver;
        let first = refresh(&root, &["go"], &runner).expect("first");
        assert_eq!(first.failed, []);
        let dir = root.join(".cache/dx/ide/go");
        let wrapper = dir.join("gopackagesdriver.cmd");
        let text = std::fs::read_to_string(&wrapper).expect("wrapper");
        assert!(text.contains("BUILD_WORKSPACE_DIRECTORY="), "{text}");
        assert!(text.contains("a%%b"), "{text}");
        assert!(!dir.join("gopackagesdriver").exists());
        assert_eq!(missing_outputs(&root), Vec::<String>::new());
        assert!(!refresh(&root, &["go"], &runner).expect("second").ran);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn an_unknown_command_is_an_error_not_a_panic() {
        let scratch = dx_test_scratch::tempdir("dx-ide-unknown-");
        let root = scratch.path();
        let plugin = Plugin {
            commands: &[("nope", "nope")],
            targets: &[],
            needs: Needs::Languages(&["typescript"]),
            name: "bogus",
            outputs: &[],
            write: fail,
        };
        let runner = fake(root);
        let error = refresh_with(root, &["typescript"], &runner, &[&plugin]).unwrap_err();
        assert!(error.message().contains("nope/lang.json"), "{error:?}");
        assert_eq!(runner.calls.get(), 0);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn go_refuses_a_driver_path_that_is_not_utf8() {
        let scratch = dx_test_scratch::tempdir("dx-ide-go-bytes-");
        let root = scratch.path();
        let mut runner = fake(root);
        runner.lib = root
            .join(dx_test_scratch::non_utf8_name("st", "ore"))
            .join("gopackagesdriver");
        let report = refresh(root, &["go"], &runner).expect("refresh");
        assert_eq!(report.failed.len(), 1, "{report:?}");
        for output in go::PLUGIN.outputs {
            assert!(!root.join(".cache/dx/ide/go").join(output).exists());
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    fn python_keeps_package_names_that_are_not_utf8() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-bytes-");
        let root = scratch.path();
        std::fs::write(
            root.join(python::lock_name()),
            "version = 1\n[[package]]\nname = \"requests\"\nversion = \"2\"\nsource = { registry = \"x\" }\n",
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
            groups: Groups::from([("//:group", Ok(vec![root.join("store/requests.install")]))]),
            lib: interpreter,
            more: Vec::new(),
            queries: RefCell::default(),
        };
        let report = refresh(root, &["python"], &runner).expect("refresh");
        assert_eq!(report.failed, []);
        let linked = root.join(".cache/dx/ide/python/site-packages");
        assert!(linked.join(odd).exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_changed_python_lock_runs_the_refresh_again() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-lock-");
        let root = scratch.path();
        std::fs::write(root.join(python::lock_name()), "version = 1\n").expect("lock");
        let interpreter = root.join("store").join("python3");
        std::fs::create_dir_all(root.join("store")).expect("store");
        std::fs::write(&interpreter, "").expect("interpreter");
        let runner = Fake {
            aquery: String::new(),
            calls: Cell::new(0),
            groups: Groups::new(),
            lib: interpreter,
            more: Vec::new(),
            queries: RefCell::default(),
        };
        assert!(refresh(root, &["python"], &runner).expect("first").ran);
        assert!(!refresh(root, &["python"], &runner).expect("second").ran);
        std::fs::write(
            root.join(python::lock_name()),
            "version = 1\nrevision = 1\n",
        )
        .expect("lock");
        assert!(refresh(root, &["python"], &runner).expect("third").ran);
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn rust_analyzer_copies_the_launchers_and_a_rerun_is_a_no_op() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = dx_test_scratch::tempdir("dx-ide-rust-");
        let root = scratch.path();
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
        let first = refresh(root, &["rust"], &runner).expect("first");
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
        assert!(!refresh(root, &["rust"], &runner).expect("second").ran);
        scratch.close().expect("cleanup");
    }
}
