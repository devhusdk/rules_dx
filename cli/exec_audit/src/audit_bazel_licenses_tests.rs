use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet};
use dx_audit::locks::{BazelInput, BazelSource, parse_bazel_inputs};
use dx_audit::outcome::FamilyStatus;
use dx_output::Threshold;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_test_scratch::write_file;

use super::{ModuleSources, PARTIAL_QUERY, in_target_deps};
use crate::audit_families::LicenseResult;
use crate::audit_license::{CrateLicenseBuild, run_license};
use crate::audit_locks::AuditTarget;
use crate::audit_uncovered::FoundFiles;

struct Sources {
    base: String,
    queries: RefCell<Vec<String>>,
}

impl Sources {
    fn answer(code: i32, stdout: String) -> io::Result<QueryResult> {
        Ok(QueryResult {
            code: Some(code),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    }
}

impl QueryRunner for Sources {
    fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Self::answer(0, format!("{}\n", self.base))
    }

    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.queries.borrow_mut().push(argv.join(" "));
        let location = format!("{}/external/declares+/BUILD.bazel:3:8", self.base);
        let declared = serde_json::json!({"type": "RULE", "rule": {
            "location": location,
            "attribute": [{"name": "kind", "stringValue": "@@package_metadata+//licenses/spdx:MIT"}],
        }});
        Self::answer(PARTIAL_QUERY, format!("{declared}\n"))
    }
}

#[test]
fn a_module_license_comes_from_its_files_or_its_declaration() {
    let scratch = dx_test_scratch::tempdir("dx-module-licenses-");
    let mit = spdx::license_id("MIT")
        .map(spdx::LicenseId::text)
        .unwrap_or_default();
    let write = |rel: &str, text: &str| {
        let path = scratch.path().join("external").join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        fs::write(path, text).expect("license");
    };
    write("files+/LICENSE", mit);
    write("files+/licenses/other.txt", "not a root license file");
    write("nested+/nested-1.2/COPYING", mit);
    write("declares+/README", "no license file");
    write("silent+/README", "no license file");

    let dep = |name: &str, version: &str| {
        format!(
            "\"https://bcr.example/modules/{name}/{version}/source.json\": \"{}\"",
            "0".repeat(64)
        )
    };
    let lock = format!(
        "{{\"lockFileVersion\": 26, \"registryFileHashes\": {{{}}}}}",
        [
            dep("files", "1.0"),
            dep("nested", "1.2.bcr.3"),
            dep("declares", "1.0"),
            dep("silent", "1.0"),
            dep("absent", "1.0"),
        ]
        .join(",")
    );
    let inventory = parse_bazel_inputs("module(name = \"app\")", &lock, &|_| Ok(String::new()))
        .expect("inventory");
    assert!(
        inventory
            .inputs
            .iter()
            .all(|input| input.source == BazelSource::Registry)
    );
    let sources = Sources {
        base: scratch.path().to_string_lossy().into_owned(),
        queries: RefCell::default(),
    };
    let licenses = ModuleSources {
        bazel_options: &[],
        offline: true,
        queries: &sources,
        startup: &[],
    }
    .licenses(scratch.path(), &inventory.inputs)
    .expect("licenses");
    let found: Vec<(&str, Option<&str>, bool)> = licenses
        .found
        .iter()
        .map(|((name, _), module)| (name.as_str(), module.license.as_deref(), module.has_text))
        .collect();
    assert_eq!(
        found,
        [
            ("declares", Some("MIT"), false),
            ("files", Some("MIT"), true),
            ("nested", Some("MIT"), true),
            ("silent", None, false),
        ]
    );
    assert_eq!(licenses.unread, ["absent@1.0"]);
    assert!(
        sources
            .queries
            .borrow()
            .iter()
            .all(|argv| argv.contains("--repository_disable_download"))
    );
}

#[test]
fn a_license_text_is_never_read_from_the_dx_policy_file() {
    let scratch = dx_test_scratch::tempdir("dx-module-policy-");
    let mit = spdx::license_id("MIT")
        .map(spdx::LicenseId::text)
        .unwrap_or_default();
    write_file(scratch.path(), "external/policy+/LICENSE", mit);
    write_file(
        scratch.path(),
        "external/policy+/license.toml",
        "[distribution]\n",
    );
    let inventory = inventory(&["policy"], "");
    let sources = Linked::new(scratch.path(), 0, "");
    let licenses = sources
        .module_sources()
        .licenses(scratch.path(), &inventory)
        .expect("licenses");
    let judged: Vec<Option<&str>> = licenses
        .found
        .values()
        .map(|module| module.license.as_deref())
        .collect();
    assert_eq!(judged, [Some("MIT")]);
}

type Graph = &'static [(&'static str, &'static [&'static str])];

struct Linked {
    base: String,
    code: i32,
    expressions: RefCell<Vec<String>>,
    graph: Graph,
    deps: &'static str,
    queries: RefCell<Vec<Vec<String>>>,
}

impl Linked {
    fn new(base: &Path, code: i32, deps: &'static str) -> Self {
        Self {
            base: base.to_string_lossy().into_owned(),
            code,
            expressions: RefCell::default(),
            graph: &[],
            deps,
            queries: RefCell::default(),
        }
    }

    fn module_sources(&self) -> ModuleSources<'_> {
        ModuleSources {
            bazel_options: &[],
            offline: false,
            queries: self,
            startup: &[],
        }
    }
}

impl QueryRunner for Linked {
    fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Sources::answer(0, format!("{}\n", self.base))
    }

    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.queries.borrow_mut().push(argv.to_vec());
        if let Some(path) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--query_file="))
        {
            let expression = fs::read_to_string(path)?;
            let labels: Vec<&str> = self
                .graph
                .iter()
                .filter(|(from, _)| expression.contains(&format!("\"{from}\"")))
                .flat_map(|(_, to)| to.iter().copied())
                .chain(
                    expression
                        .starts_with("deps(set(\"//...\")")
                        .then_some("//app:app"),
                )
                .collect();
            self.expressions.borrow_mut().push(expression);
            return Sources::answer(0, labels.join("\n"));
        }
        if !argv.iter().any(|arg| arg == "cquery") {
            return Sources::answer(0, String::new());
        }
        Ok(QueryResult {
            code: Some(self.code),
            stdout: self.deps.as_bytes().to_vec(),
            stderr: b"Loading\nERROR: no such package 'broken'\nERROR: build failed\n".to_vec(),
        })
    }
}

struct NoRunner;

impl dx_process::Runner for NoRunner {
    fn run(
        &self,
        argv: &[String],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        Err(io::Error::other(argv.join(" ")))
    }
}

fn lock(names: &[&str]) -> String {
    let hashes: Vec<String> = names
        .iter()
        .map(|name| {
            format!(
                "\"https://bcr.example/modules/{name}/1.0/source.json\": \"{}\"",
                "0".repeat(64)
            )
        })
        .collect();
    format!(
        "{{\"lockFileVersion\": 26, \"registryFileHashes\": {{{}}}}}",
        hashes.join(",")
    )
}

fn inventory(names: &[&str], module: &str) -> Vec<BazelInput> {
    parse_bazel_inputs(module, &lock(names), &|_| Ok(String::new()))
        .expect("inventory")
        .inputs
}

fn judged(code: i32, deps: &'static str, internal: &str) -> (LicenseResult, Vec<Vec<String>>) {
    let (result, queries, _) = walked(code, deps, internal, &[]);
    (result, queries)
}

fn walked(
    code: i32,
    deps: &'static str,
    internal: &str,
    graph: Graph,
) -> (LicenseResult, Vec<Vec<String>>, Vec<String>) {
    let scratch = dx_test_scratch::tempdir("dx-linked-modules-");
    write_file(scratch.path(), "MODULE.bazel", "module(name = \"app\")\n");
    write_file(
        scratch.path(),
        "MODULE.bazel.lock",
        &lock(&["linked", "tool"]),
    );
    write_file(scratch.path(), "license.toml", internal);
    let set = ResolvedSet {
        dir: String::new(),
        ecosystem: Ecosystem::Bazel,
        locks: vec!["MODULE.bazel.lock".to_owned()],
        manifests: vec!["MODULE.bazel".to_owned()],
        name: "bazel".to_owned(),
        repository: None,
        unread: None,
    };
    let sources = Linked {
        graph,
        ..Linked::new(scratch.path(), code, deps)
    };
    let result = run_license(
        scratch.path(),
        &[AuditTarget {
            go_builds: None,
            set: &set,
        }],
        &FoundFiles::default(),
        &["//...".to_owned()],
        Threshold::Warning,
        "2026-01-01",
        &CrateLicenseBuild {
            bazel_options: &[],
            excludes: &["//skipped/...".to_owned()],
            list_all: false,
            nonce: 0,
            registry_manifests: &|urls| vec![None; urls.len()],
            offline: false,
            pid: 0,
            queries: &sources,
            runner: &NoRunner,
            startup: &[],
            temp_dir: scratch.path(),
        },
    );
    (
        result,
        sources.queries.into_inner(),
        sources.expressions.into_inner(),
    )
}

fn said(result: &LicenseResult, rule: &str) -> String {
    result
        .diagnostics
        .iter()
        .filter(|event| event.rule.as_deref() == Some(rule))
        .map(|event| event.message.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn only_modules_in_target_deps_are_judged_as_shipped() {
    let (result, queries) = judged(0, "//app:app\n@@linked+//:lib\n", "");
    assert_eq!(result.status, FamilyStatus::Findings, "{}", result.detail);
    assert_eq!(
        said(&result, "license/UNKNOWN"),
        "linked@1.0 license UNKNOWN denied in distributed"
    );
    assert!(
        said(&result, "license/internal-modules").ends_with(": tool@1.0 UNKNOWN"),
        "{:?}",
        result.diagnostics
    );
    let cquery = queries
        .iter()
        .find(|argv| argv.iter().any(|arg| arg == "cquery"))
        .expect("cquery");
    assert!(cquery.iter().any(|arg| arg == "--notool_deps"));
    assert_eq!(
        cquery.last().map(String::as_str),
        Some(
            "deps(set(\"//...\") except kind(\"^_dx_subcommand rule$\", set(\"//...\")) except set(\"//skipped/...\"))"
        )
    );
}

#[test]
fn a_module_behind_another_platforms_select_branch_is_judged_as_shipped() {
    let (result, _, expressions) = walked(
        0,
        "//app:app\n",
        "",
        &[
            ("//app:app", &["@@linked+//:windows", "@@+pip+hub//:wheel"]),
            ("@@+pip+hub//:wheel", &["@@tool+//:lib"]),
        ],
    );
    assert_eq!(
        said(&result, "license/UNKNOWN"),
        "linked@1.0 license UNKNOWN denied in distributed"
    );
    assert!(
        said(&result, "license/internal-modules").ends_with(": tool@1.0 UNKNOWN"),
        "{:?}",
        result.diagnostics
    );
    assert!(
        expressions
            .iter()
            .all(|expression| !expression.contains("+pip+hub")),
        "{expressions:?}"
    );
}

#[test]
fn a_failed_cquery_leaves_the_license_check_incomplete() {
    let (result, _) = judged(1, "", "");
    assert_eq!(result.status, FamilyStatus::Incomplete);
    assert!(
        result.detail.contains("no such package 'broken'"),
        "{}",
        result.detail
    );
    assert_eq!(said(&result, "license/internal-modules"), "");
}

#[test]
fn an_internal_workspace_needs_no_cquery() {
    let (result, queries) = judged(1, "", "[distribution]\ninternal = [\"//...\"]\n");
    assert_eq!(result.status, FamilyStatus::Clean, "{}", result.detail);
    assert!(
        queries
            .iter()
            .all(|argv| !argv.iter().any(|arg| arg == "cquery"))
    );
}

#[test]
fn a_repository_links_the_module_or_platform_variant_it_comes_from() {
    let spec = |repo: &str, platform: &str| {
        serde_json::json!({
            "repoRuleId": "@@tool+//:rules.bzl%tool_repo",
            "attributes": {"platform": platform, "urls": [format!("https://example.com/{repo}")]},
        })
    };
    let lock = serde_json::json!({
        "lockFileVersion": 26,
        "registryFileHashes": {},
        "moduleExtensions": {"@@tool+//:ext.bzl%ext": {"general": {"generatedRepoSpecs": {
            "zig_linux": spec("zig_linux", "linux"),
            "zig_macos": spec("zig_macos", "macos"),
            "other_linux": spec("other_linux", "linux"),
        }}}},
    })
    .to_string();
    let inputs = parse_bazel_inputs("module(name = \"app\")", &lock, &|_| Ok(String::new()))
        .expect("inventory")
        .inputs;
    let linked = BTreeSet::from(["tool++ext+zig_linux".to_owned()]);
    let names: Vec<String> = in_target_deps(&inputs, &linked)
        .into_iter()
        .map(|input| input.name)
        .collect();
    assert_eq!(names, ["zig_linux", "zig_macos"]);
}
