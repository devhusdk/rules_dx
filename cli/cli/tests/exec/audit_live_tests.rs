use super::test_support::{
    Harness, SeenEnv, TEST_AUDIT_TODAY, events_of_kind, finished_event, json_events, runs_git,
};
use alloc::rc::Rc;
use core::cell::RefCell;
use dx_adopt::dependency_sets::{Ecosystem, GO_CONFIG_REPOSITORY};
use dx_audit::AuditFamily;
use dx_audit::advisory;
use dx_audit::advisory_live::AdvisoryLoadError;
use dx_audit::exception::ExceptionProblem;
use dx_audit::secrets;
use dx_audit::secrets::TOOL_ENV_VAR;
use dx_audit::secrets::TOOL_LABEL;
use dx_error::code::ErrorCode;
use dx_exec_audit::audit_clean_code;
use dx_plan::args;
use dx_plan::resolve::QueryResult;
use dx_plan::resolve::QueryRunner;
use dx_process::{ChildStatus, Runner};
use dx_process_core::capture;
use dx_process_core::capture::DEFAULT_TIMEOUT;
use serde_json::json;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::thread;

const NPM_LOCK: &str = "lockfileVersion: '9.0'\n\npackages:\n\n  'react@18.2.0':\n    resolution: {integrity: sha512-abc}\n";
pub(super) const GO_ADVISORY: &str = r#"[{"id":"GHSA-go-test-0001","package":"github.com/google/go-cmp","versions":">=v0.5.0, <v0.7.0","severity":"high","fixed":["v0.7.0"],"set":"go"}]"#;
const GO_PACKAGE: &str = "github.com/google/go-cmp";
const GO_RULE: &str = "vuln/GHSA-go-test-0001";
const GO_FINDING: &str = "github.com/google/go-cmp@v0.6.0 vulnerable to GHSA-go-test-0001 (severity high; fixed in v0.7.0)";
const ONE_VULNERABILITY: &str =
    "audit security: 0 secret findings, 1 vulnerability finding, 0 uncovered files or hubs";
const ONE_LICENSE_FINDING: &str = "audit license: 1 license finding";

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Reported {
    pub complete: bool,
    pub diagnostics: Vec<(Option<String>, String)>,
    pub errors: Vec<(String, String)>,
    pub exit: i32,
    pub notices: Vec<String>,
}

impl Reported {
    pub(super) fn clean(family: AuditFamily) -> Self {
        Self {
            complete: true,
            diagnostics: Vec::new(),
            errors: Vec::new(),
            exit: 0,
            notices: vec![audit_clean_code(family).name().to_owned()],
        }
    }

    pub(super) fn findings(message: &str, diagnostics: &[(&str, &str)]) -> Self {
        Self {
            complete: true,
            ..Self::failed(ErrorCode::AuditFailed, message, diagnostics)
        }
    }

    pub(super) fn failed(code: ErrorCode, message: &str, diagnostics: &[(&str, &str)]) -> Self {
        Self {
            complete: false,
            diagnostics: diagnostics
                .iter()
                .map(|&(rule, text)| (Some(rule.to_owned()), text.to_owned()))
                .collect(),
            errors: vec![(code.name().to_owned(), message.to_owned())],
            exit: 1,
            notices: Vec::new(),
        }
    }

    pub(super) fn without_error_messages(self) -> Self {
        Self {
            errors: self
                .errors
                .into_iter()
                .map(|(code, _)| (code, String::new()))
                .collect(),
            ..self
        }
    }
}

pub(super) fn reported(exit: i32, out: &str) -> Reported {
    let events = json_events(out);
    let text = |value: &serde_json::Value| value.as_str().expect("string field").to_owned();
    let finished = finished_event(&events);
    assert_eq!(finished["exit_code"], serde_json::json!(exit), "{out}");
    Reported {
        complete: finished["results_complete"]
            .as_bool()
            .expect("results_complete"),
        diagnostics: events_of_kind(&events, "diagnostic")
            .into_iter()
            .map(|event| {
                (
                    event["rule"].as_str().map(str::to_owned),
                    text(&event["message"]),
                )
            })
            .collect(),
        errors: events_of_kind(&events, "error")
            .into_iter()
            .map(|event| (text(&event["code"]), text(&event["message"])))
            .collect(),
        exit,
        notices: events_of_kind(&events, "notice")
            .into_iter()
            .map(|event| text(&event["code"]))
            .collect(),
    }
}

pub(super) fn run_reported(
    argv: &[&str],
    runner: &AuditRunner,
    setup: &dyn Fn(&Harness),
) -> Reported {
    run_reported_on(argv, runner, TEST_AUDIT_TODAY, setup)
}

fn run_reported_on(
    argv: &[&str],
    runner: &AuditRunner,
    audit_today: &str,
    setup: &dyn Fn(&Harness),
) -> Reported {
    let mut words = argv.to_vec();
    words.push("--output=json");
    let (code, out, _err) = run_on(&offline_security(&words), runner, audit_today, setup);
    reported(code, &out)
}

pub(super) fn run_reported_online(
    argv: &[&str],
    runner: &AuditRunner,
    setup: &dyn Fn(&Harness),
) -> Reported {
    let mut words: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
    words.push("--output=json".to_owned());
    let (code, out, _err) = run_on(&words, runner, TEST_AUDIT_TODAY, setup);
    reported(code, &out)
}

pub(super) const CLEAN_SARIF: &str =
    r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"gitleaks"}},"results":[]}]}"#;

pub(super) struct AuditRunner {
    pub bep: Option<Vec<u8>>,
    pub calls: Rc<RefCell<Vec<Vec<String>>>>,
    pub code: Option<i32>,
    pub envs: SeenEnv,
    pub sarif: Option<String>,
    pub trivy_report: Option<String>,
}

impl AuditRunner {
    pub(super) fn clean() -> Self {
        Self {
            bep: None,
            calls: Rc::new(RefCell::new(Vec::new())),
            code: Some(0),
            envs: Rc::new(RefCell::new(Vec::new())),
            sarif: Some(CLEAN_SARIF.to_owned()),
            trivy_report: None,
        }
    }

    pub(super) fn with_sarif(code: Option<i32>, sarif: &str) -> Self {
        Self {
            bep: None,
            calls: Rc::new(RefCell::new(Vec::new())),
            code,
            envs: Rc::new(RefCell::new(Vec::new())),
            sarif: Some(sarif.to_owned()),
            trivy_report: None,
        }
    }
}

fn trivy_severity_filter(report: &str, severities: &str) -> String {
    let kept: Vec<&str> = severities.split(',').collect();
    let mut value: serde_json::Value = serde_json::from_str(report).expect("fake trivy report");
    for result in value["Results"].as_array_mut().into_iter().flatten() {
        if let Some(found) = result["Vulnerabilities"].as_array_mut() {
            found.retain(|vuln| kept.contains(&vuln["Severity"].as_str().unwrap_or_default()));
        }
    }
    value.to_string()
}

impl Runner for AuditRunner {
    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        if var == TOOL_ENV_VAR {
            dx_process::PinnedVar::Path(PathBuf::from(hermetic_gitleaks()))
        } else if var == "DX_TRIVY_BIN" && self.trivy_report.is_some() {
            dx_process::PinnedVar::Path(PathBuf::from(hermetic_trivy()))
        } else {
            dx_process::PinnedVar::Unset
        }
    }

    fn run(&self, argv: &[String], _cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.calls.borrow_mut().push(argv.to_vec());
        self.envs.borrow_mut().push(
            env.iter()
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        );
        if let Some(bep) = self.bep.as_ref()
            && let Some(path) = argv
                .iter()
                .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            fs::write(path, bep).expect("write the fake build events");
        }
        if let Some(sarif) = self.sarif.as_ref() {
            for (index, arg) in argv.iter().enumerate() {
                if arg == "--report-path"
                    && let Some(path) = argv.get(index.saturating_add(1))
                {
                    fs::write(path, sarif.as_bytes()).expect("write the fake report");
                }
            }
        }
        if argv.iter().any(|arg| arg == "--download-db-only")
            && let Some(at) = argv.iter().position(|arg| arg == "--cache-dir")
            && let Some(cache) = argv.get(at.saturating_add(1))
        {
            let db = Path::new(cache).join("db");
            fs::create_dir_all(&db).expect("fake trivy db");
            fs::write(db.join("metadata.json"), "{}").expect("fake trivy metadata");
        }
        if let Some(report) = self.trivy_report.as_ref() {
            let after = |flag: &str| {
                let at = argv.iter().position(|arg| arg == flag)?;
                argv.get(at.saturating_add(1))
            };
            if let Some(path) = after("--output") {
                let report = after("--severity").map_or_else(
                    || report.clone(),
                    |severities| trivy_severity_filter(report, severities),
                );
                fs::write(path, report.as_bytes()).expect("write the fake report");
            }
        }
        Ok(ChildStatus::new(self.code, None))
    }

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.run(argv, cwd, env)
    }
}

struct UnpinnedRunner(AuditRunner, dx_process::PinnedVar);

impl Runner for UnpinnedRunner {
    fn pinned_tool(&self, _var: &str) -> dx_process::PinnedVar {
        self.1.clone()
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.0.run(argv, cwd, env)
    }

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.0.run(argv, cwd, env)
    }
}

struct RealGitleaks {
    tool: PathBuf,
}

impl Runner for RealGitleaks {
    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        if var == TOOL_ENV_VAR {
            dx_process::PinnedVar::Path(self.tool.clone())
        } else {
            dx_process::PinnedVar::Unset
        }
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.run_hermetic(argv, cwd, env)
    }

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        dx_process::runner::BinaryLauncher::new(dx_process::runner::InheritStdout::Never, |_| {})
            .run_hermetic(argv, cwd, env)
    }
}

struct RealGit;

impl QueryRunner for RealGit {
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if !runs_git(argv) {
            return Err(io::Error::other(format!("unexpected query {argv:?}")));
        }
        let output = capture::run_captured(capture::git(cwd).args(&argv[1..]), DEFAULT_TIMEOUT)
            .map_err(io::Error::other)?;
        Ok(QueryResult {
            code: output.code,
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }
}

pub(super) fn hermetic_gitleaks() -> String {
    dx_testing::hermetic_tool("gitleaks", true)
}

pub(super) fn hermetic_trivy() -> String {
    dx_testing::hermetic_tool("trivy", true)
}

pub(super) fn run_with(
    argv: &[&str],
    runner: &AuditRunner,
    setup: &dyn Fn(&Harness),
) -> (i32, String, String) {
    run_on(&offline_security(argv), runner, TEST_AUDIT_TODAY, setup)
}

pub(super) fn manifest_of(ecosystem: Ecosystem) -> &'static str {
    ecosystem.manifest_name()
}

fn hubs_module() -> String {
    format!(
        r#"
crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(
    name = "cargo",
    cargo_lock = "//cc/private/tools/context:{cargo_lock}",
    cargo_toml = "//cc/private/tools/context:{cargo_manifest}",
)
use_repo(crate, "cargo")

maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
maven.from_toml(
    name = "maven",
    libs_versions_toml = "//third_party/jvm:gradle/libs.versions.toml",
)
maven.install(
    name = "maven",
    lock_file = "//third_party/jvm:{maven_lock}",
)
use_repo(maven, "maven")

npm = use_extension("@aspect_rules_js//npm:extensions.bzl", "npm")
npm.npm_translate_lock(name = "npm", pnpm_lock = "//:{npm_lock}")
npm.npm_translate_lock(name = "npm-adopt", pnpm_lock = "//javascript/tests/fixtures/adopt_js_ts:{npm_lock}")
npm.npm_translate_lock(name = "npm-adopt-polyglot", pnpm_lock = "//examples/adopt-polyglot:{npm_lock}")
npm.npm_translate_lock(name = "npm-tools", pnpm_lock = "//javascript/private/quality:{npm_lock}")
use_repo(npm, "npm", "npm-adopt", "npm-adopt-polyglot", "npm-tools")

go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//third_party/go:{go_mod}")
use_repo(go_deps, "com_github_google_go_cmp")

nuget = use_extension("//csharp:extensions.bzl", "nuget")
nuget.lock(name = "nuget", lock = "//third_party/dotnet:{nuget_lock}")
use_repo(nuget, "nuget")
"#,
        cargo_lock = Ecosystem::Cargo.lockfile(),
        cargo_manifest = manifest_of(Ecosystem::Cargo),
        maven_lock = Ecosystem::Maven.lockfile(),
        npm_lock = Ecosystem::Npm.lockfile(),
        nuget_lock = Ecosystem::Nuget.lockfile(),
        go_mod = manifest_of(Ecosystem::Go),
    )
}

pub(super) fn stand_go_builds(harness: &Harness, prefix: &str, builds: &[(&str, &str)]) {
    let mut paths = Vec::new();
    for &(module, version) in builds {
        let name = dx_gomod::repository_name(module);
        paths.push(json!({"key": name, "value": module}));
        harness.query.stand_repo_definition(
            &format!("{prefix}{name}"),
            &json!([{"name": "version", "stringValue": version}]),
        );
    }
    harness.query.stand_repo_definition(
        &format!("{prefix}{GO_CONFIG_REPOSITORY}"),
        &json!([{"name": "importpaths", "stringDictValue": paths}]),
    );
}

pub(super) fn write_hubs(harness: &Harness) {
    harness.write_source("MODULE.bazel", &hubs_module());
    harness.query.stand_repo_mapping(&[
        ("cargo", "rules_rs++crate+cargo"),
        (
            "com_github_google_go_cmp",
            "gazelle++go_deps+com_github_google_go_cmp",
        ),
        ("maven", "rules_jvm_external++maven+maven"),
        ("npm", "aspect_rules_js++npm+npm"),
        ("npm-adopt", "aspect_rules_js++npm+npm-adopt"),
        (
            "npm-adopt-polyglot",
            "aspect_rules_js++npm+npm-adopt-polyglot",
        ),
        ("npm-tools", "aspect_rules_js++npm+npm-tools"),
        ("nuget", "+nuget+nuget"),
    ]);
    stand_go_builds(
        harness,
        "gazelle++go_deps+",
        &[
            (
                "github.com/bazelbuild/buildtools",
                "v0.0.0-20250930140053-2eb4fccefb52",
            ),
            ("github.com/google/go-cmp", "v0.6.0"),
            ("github.com/pmezard/go-difflib", "v1.0.0"),
        ],
    );
    for (target, input) in [
        ("//:demo", "@npm//:react"),
        ("//cc/private/tools/context:hello", "@cargo//:serde"),
        (
            "//examples/adopt-polyglot/frontend:frontend",
            "@npm-adopt-polyglot//:react",
        ),
        (
            "//javascript/tests/fixtures/adopt_js_ts:app",
            "@npm-adopt//:react",
        ),
        ("//third_party/dotnet:dotnet", "@nuget//:xunit"),
        ("//third_party/go:go", "@com_github_google_go_cmp//cmp"),
        ("//third_party/jvm:maven_install", "@maven//:junit_junit"),
    ] {
        harness.query.stand_inputs(target, &[input]);
    }
}

pub(super) fn offline_security(argv: &[&str]) -> Vec<String> {
    let mut words: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
    if words.first().is_some_and(|verb| verb == "security")
        && !words.iter().any(|word| word == "--offline")
    {
        words.insert(1, "--offline".to_owned());
    }
    words
}

fn run_on(
    argv: &[String],
    runner: &AuditRunner,
    audit_today: &str,
    setup: &dyn Fn(&Harness),
) -> (i32, String, String) {
    use core::sync::atomic::{AtomicU64, Ordering};
    use dx_plan::args::parse;
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let invocation = parse(argv).expect("parse");
    let mut harness = Harness::new(&format!(
        "audit-live-{}-{}-{}",
        thread::current().name().unwrap_or("test").replace(':', "_"),
        argv.join("-").replace('/', "_"),
        id
    ));
    harness.audit_today = Some(audit_today.to_owned());
    write_hubs(&harness);
    setup(&harness);
    harness.execute_with(&invocation, runner)
}

pub(super) fn clean_workspace(harness: &Harness) {
    write_all_lock_families(harness);
    write_cargo_inventory_licenses(harness);
}

pub(super) fn clean_workspace_with_advisories(harness: &Harness) {
    clean_workspace(harness);
    write_all_empty_advisories(harness);
}

pub(super) fn write_all_lock_families(harness: &Harness) {
    write_cargo_lock(harness);
    write_npm_locks(harness);
    write_maven_lock(harness);
    write_nuget_lock(harness);
    write_go_mod(harness);
}

pub(super) fn write_all_lock_families_with_advisories(harness: &Harness) {
    write_all_lock_families(harness);
    write_all_empty_advisories(harness);
}

pub(super) fn write_cargo_license_set(harness: &Harness) {
    write_cargo_lock(harness);
    write_cargo_inventory_licenses(harness);
}

pub(super) fn write_cargo_lock(harness: &Harness) {
    harness.write_source(
        &format!("cc/private/tools/context/{}", Ecosystem::Cargo.lockfile()),
        "[[package]]\nname = \"serde\"\nversion = \"1.0.100\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
    );
    seed_yanked(harness, "cargo", &["serde"]);
}

fn write_empty_cargo_lock(harness: &Harness) {
    harness.write_source(
        &format!("cc/private/tools/context/{}", Ecosystem::Cargo.lockfile()),
        "[[package]]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
}

pub(super) fn write_maven_lock(harness: &Harness) {
    harness.write_source(
        &format!("third_party/jvm/{}", Ecosystem::Maven.lockfile()),
        r#"{"artifacts": {}}"#,
    );
}

pub(super) fn write_nuget_lock(harness: &Harness) {
    harness.write_source(
        &format!("third_party/dotnet/{}", manifest_of(Ecosystem::Nuget)),
        "<Project />\n",
    );
    harness.write_dx_lock(
        &format!("third_party/dotnet/{}", Ecosystem::Nuget.lockfile()),
        "nuget",
        &serde_json::json!([]),
    );
}

pub(super) fn write_mit_licenses(harness: &Harness) {
    harness.write_source(
        "license.toml",
        "[policy.distributed]\nallow = [\"MIT\"]\nreview = []\ndeny = []\n",
    );
}

pub(super) fn write_cargo_inventory_licenses(harness: &Harness) {
    harness.write_source(
        "license.toml",
        "[policy.distributed]\nallow = [\"MIT\"]\nreview = []\ndeny = []\n\n[[inventory]]\npackage = \"serde\"\nfamily = \"cargo\"\nlicense = \"MIT\"\nversions = \"1.0.100\"\ntext_present = true\n",
    );
}

pub(super) fn write_go_mod(harness: &Harness) {
    harness.write_source(
        &format!("third_party/go/{}", manifest_of(Ecosystem::Go)),
        "module rules_dx/third_party/go\n\ngo 1.24.12\n\nrequire (\n\tgithub.com/bazelbuild/buildtools v0.0.0-20250930140053-2eb4fccefb52 // indirect\n\tgithub.com/google/go-cmp v0.6.0\n\tgithub.com/pmezard/go-difflib v1.0.0\n)\n",
    );
}

fn npm_family_locks() -> [String; 3] {
    let lock = Ecosystem::Npm.lockfile();
    [
        format!("javascript/tests/fixtures/adopt_js_ts/{lock}"),
        format!("examples/adopt-polyglot/{lock}"),
        format!("javascript/private/quality/{lock}"),
    ]
}

pub(super) fn write_npm_locks(harness: &Harness) {
    harness.write_source(Ecosystem::Npm.lockfile(), NPM_LOCK);
    for rel in npm_family_locks() {
        harness.write_source(&rel, NPM_LOCK);
    }
}

pub(super) fn write_advisory(harness: &Harness, set: &str, json: &str) {
    let family = advisory::advisory_family(set).expect("supported set needs a family");
    write_cached(harness, family, json);
}

pub(super) fn write_cached(harness: &Harness, family: &str, json: &str) {
    harness.write_source(&format!(".cache/dx/advisory/{family}.json"), json);
}

fn yanked_rel(key: &str) -> String {
    let family = advisory::yanked_family(key).expect("a set with yanked versions");
    format!(".cache/dx/advisory/{family}.json")
}

fn edit_yanked(
    harness: &Harness,
    key: &str,
    edit: &dyn Fn(&mut serde_json::Map<String, serde_json::Value>),
) {
    let rel = yanked_rel(key);
    let mut map = fs::read_to_string(harness.workspace.join(&rel))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    edit(&mut map);
    harness.write_source(&rel, &serde_json::Value::Object(map).to_string());
}

pub(super) fn seed_yanked(harness: &Harness, key: &str, names: &[&str]) {
    edit_yanked(harness, key, &|map| {
        for name in names {
            let _unused = map
                .entry((*name).to_owned())
                .or_insert_with(|| serde_json::json!([]));
        }
    });
}

pub(super) fn write_yanked(harness: &Harness, key: &str, name: &str, versions: &[&str]) {
    edit_yanked(harness, key, &|map| {
        drop(map.insert(name.to_owned(), serde_json::json!(versions)));
    });
}

#[test]
pub(super) fn audit_live_yanked_cargo_version_fails_the_audit() {
    let reported = run_reported(
        &["security", "//cc/private/tools/context:hello"],
        &AuditRunner::clean(),
        &|harness| {
            write_cargo_lock(harness);
            write_advisory(harness, "cargo", "[]");
            write_yanked(harness, "cargo", "serde", &["1.0.100"]);
        },
    );
    assert_eq!(
        reported,
        Reported::findings(
            ONE_VULNERABILITY,
            &[(
                "vuln/YANKED-1.0.100",
                "serde@1.0.100 is yanked from crates.io"
            )]
        )
    );
}

#[test]
pub(super) fn audit_live_missing_yanked_data_is_never_clean() {
    let workspace = RefCell::new(PathBuf::new());
    let run = |extra: &[&str]| {
        let mut argv = vec!["security"];
        argv.extend_from_slice(extra);
        argv.push("//cc/private/tools/context:hello");
        run_reported_online(&argv, &AuditRunner::clean(), &|harness| {
            write_cargo_lock(harness);
            write_advisory(harness, "cargo", "[]");
            harness.write_source(&yanked_rel("cargo"), "{}");
            drop(workspace.replace(harness.workspace.clone()));
        })
    };
    assert_eq!(
        run(&[]).without_error_messages(),
        Reported::failed(ErrorCode::AdvisoryRefreshFailed, "", &[])
    );
    let offline = run(&["--offline"]);
    let missing = AdvisoryLoadError::OfflineRequired {
        set: "cargo".to_owned(),
        detail: format!(
            "{} has no yanked-version data for serde",
            advisory::cache_path(
                &workspace.borrow(),
                &format!(
                    "{}.json",
                    advisory::yanked_family("cargo").expect("a set with yanked versions")
                )
            )
            .display()
        ),
    };
    assert_eq!(
        offline,
        Reported::failed(
            ErrorCode::OfflineRequired,
            &format!("audit security: failed to assess cargo: {missing}"),
            &[]
        )
    );
}

pub(super) fn write_all_empty_advisories(harness: &Harness) {
    for set in ["cargo", "npm", "maven", "nuget", "go"] {
        write_advisory(harness, set, "[]");
    }
    seed_yanked(harness, "cargo", &["serde"]);
}

#[test]
pub(super) fn audit_live_clean_runs_gitleaks_and_exits_zero() {
    let runner = AuditRunner::clean();
    let (code, out, err) = run_with(&["security", "//..."], &runner, &|harness| {
        write_all_lock_families_with_advisories(harness);
    });
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            0i32,
            "Running audit security for //... (offline, cache-only)\naudit security: clean\ndx security/license: 1 clean, 0 failed\n",
            ""
        )
    );
    assert_eq!(runner.calls.borrow().len(), 1);
    assert_eq!(runner.calls.borrow()[0][0], hermetic_gitleaks());
    assert!(runner.calls.borrow()[0].contains(&"--redact".to_owned()));
    assert!(
        runner.envs.borrow()[0]
            .iter()
            .any(|entry| entry.0 == "TMPDIR")
    );
    assert!(
        !runner.envs.borrow()[0]
            .iter()
            .any(|entry| entry.0 == "PATH")
    );
    assert!(
        !runner.envs.borrow()[0]
            .iter()
            .any(|entry| entry.0 == "GITLEAKS_CONFIG")
    );
}

#[test]
pub(super) fn audit_live_secrets_findings_fail_with_redacted_summary() {
    let github = format!("{}{}", "ghp_", "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8");
    let generic = format!("{}{}", "sk-live-", "51H7x9yQ2wE4rT6yU8iO0p");
    let sarif = format!(
        "{{\"version\": \"2.1.0\", \"runs\": [{{\"tool\": {{\"driver\": {{\"name\": \"gitleaks\"}}}}, \"results\": [{{\"ruleId\": \"gitleaks/aws-key\", \"message\": {{\"text\": \"leaked AKIAIOSFODNN7EXAMPLE in src/app.py\"}}, \"fingerprints\": {{\"secret\": \"AKIAIOSFODNN7EXAMPLE\"}}, \"partialFingerprints\": {{\"secret/v1\": \"{github}\"}}, \"properties\": {{\"secret\": \"{generic}\"}}, \"locations\": [{{\"physicalLocation\": {{\"artifactLocation\": {{\"uri\": \"src/app.py\"}}, \"region\": {{\"snippet\": {{\"text\": \"key = 'AKIAIOSFODNN7EXAMPLE'\"}}}}}}}}]}}]}}]}}"
    );
    let runner = AuditRunner::with_sarif(Some(1i32), &sarif);
    let (code, out, err) = run_with(&["security"], &runner, &|harness| {
        write_all_lock_families_with_advisories(harness);
    });
    let summary =
        "audit security: 1 secret finding, 0 vulnerability findings, 0 uncovered files or hubs";
    let finding = "gitleaks/aws-key: gitleaks/aws-key detected in src/app.py";
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            1i32,
            format!("Running audit security for //... (offline, cache-only)\nsrc/app.py: error: {finding} [gitleaks/aws-key]\ndx security/license: 0 clean, 1 failed\n").as_str(),
            format!(
                "dx: {}: {summary}\n{}\n{}\n",
                ErrorCode::AuditFailed.name(),
                ErrorCode::AuditFailed.explanation(),
                ErrorCode::AuditFailed.next()
            )
            .as_str()
        )
    );
    let json_runner = AuditRunner::with_sarif(Some(1i32), &sarif);
    let (json_code, json_out, json_err) = run_with(
        &["security", "//...", "--output=json"],
        &json_runner,
        &|harness| {
            write_all_lock_families_with_advisories(harness);
        },
    );
    assert_eq!(
        reported(json_code, &json_out),
        Reported::findings(summary, &[("gitleaks/aws-key", finding)])
    );
    for secret in ["AKIAIOSFODNN7EXAMPLE", github.as_str(), generic.as_str()] {
        assert!(!out.contains(secret), "{out}");
        assert!(!err.contains(secret), "{err}");
        assert!(!json_out.contains(secret), "{json_out}");
        assert!(!json_err.contains(secret), "{json_err}");
    }
    assert!(runner.calls.borrow()[0].contains(&"--redact".to_owned()));
}

fn run_unpinned(
    name: &str,
    runner: &UnpinnedRunner,
    setup: &dyn Fn(&Harness),
) -> (Reported, Vec<Vec<String>>, Vec<Vec<String>>) {
    use dx_plan::args::parse;
    assert!(runner.pinned_tool(TOOL_ENV_VAR).path().is_none());
    let invocation = parse(&offline_security(&["security", "--output=json"])).expect("parse");
    let harness = Harness::new(name);
    write_hubs(&harness);
    write_all_lock_families_with_advisories(&harness);
    setup(&harness);
    let (code, out, _err) = harness.execute_with(&invocation, runner);
    let expressions = harness.query.expressions.borrow();
    let calls = harness
        .query
        .calls
        .borrow()
        .iter()
        .zip(expressions.iter())
        .filter(|&(call, expression)| {
            !expression.contains("_oci_config") && !call.contains(&"mod".to_owned())
        })
        .map(|(call, _)| call.clone())
        .collect();
    let info_calls = harness.query.info_calls.borrow().clone();
    (reported(code, &out), calls, info_calls)
}

fn unresolved_gitleaks(detail: &str) -> Reported {
    Reported::failed(
        ErrorCode::AuditFailed,
        &format!(
            "audit security: secrets auditor unavailable: could not resolve {TOOL_LABEL} through Bazel ({detail}); ambient PATH lookup is rejected; set {TOOL_ENV_VAR} with: {}",
            secrets::resolve_command(TOOL_LABEL)
        ),
        &[],
    )
}

fn script_bazel(harness: &Harness, code: i32, stdout: &str, stderr: &str) {
    harness.query.outputs.borrow_mut().push(QueryResult {
        code: Some(code),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    });
}

#[test]
fn audit_live_rejects_a_relative_gitleaks_var_before_any_query() {
    let runner = UnpinnedRunner(AuditRunner::clean(), dx_process::PinnedVar::NotAbsolute);
    let (reported, calls, info_calls) = run_unpinned("audit-relative", &runner, &|_| {});
    assert_eq!(
        reported,
        Reported::failed(
            ErrorCode::AuditFailed,
            &format!(
                "audit security: secrets auditor unavailable: {TOOL_ENV_VAR} must be an absolute path to the pinned {TOOL_LABEL} artifact; ambient PATH lookup is rejected; set it with: {}",
                secrets::resolve_command(TOOL_LABEL)
            ),
            &[]
        )
    );
    assert!(calls.is_empty(), "{calls:?}");
    assert!(info_calls.is_empty(), "{info_calls:?}");
    assert!(runner.0.calls.borrow().is_empty(), "no launch");
}

#[test]
pub(super) fn audit_live_without_hermetic_tool_fails_closed() {
    let runner = UnpinnedRunner(AuditRunner::clean(), dx_process::PinnedVar::Unset);
    let (reported, calls, info_calls) = run_unpinned("audit-no-tool", &runner, &|harness| {
        script_bazel(harness, 1, "", "ERROR: no such repository '@dx_tools'\n");
    });
    assert_eq!(
        reported,
        unresolved_gitleaks(&format!(
            "cquery for {TOOL_LABEL} failed: exit 1: ERROR: no such repository '@dx_tools'"
        ))
    );
    assert_eq!(calls.len(), 1, "{calls:?}");
    for word in ["cquery", "--output=files", TOOL_LABEL] {
        assert!(calls[0].contains(&word.to_owned()), "{calls:?}");
    }
    assert!(info_calls.is_empty(), "{info_calls:?}");
    assert!(runner.0.calls.borrow().is_empty(), "no ambient launch");
}

#[test]
pub(super) fn audit_live_resolves_gitleaks_through_bazel_when_the_var_is_unset() {
    let base = dx_test_scratch::tempdir("dx-exec-test-audit-gitleaks-base-");
    let tool = base.path().join("external").join("x").join("gitleaks");
    fs::create_dir_all(tool.parent().expect("parent")).expect("dir");
    fs::write(&tool, b"").expect("tool");
    let base_text = base.path().to_string_lossy().into_owned();
    let runner = UnpinnedRunner(AuditRunner::clean(), dx_process::PinnedVar::Unset);
    let (reported, calls, info_calls) = run_unpinned("audit-resolve-tool", &runner, &|harness| {
        script_bazel(harness, 0, "external/x/gitleaks\n", "");
        script_bazel(harness, 0, "", "");
        harness.query.script_info(&format!("{base_text}\n"));
    });
    assert_eq!(reported, Reported::clean(AuditFamily::Security));
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[1].contains(&"build".to_owned()), "{calls:?}");
    assert_eq!(calls[1].last().map(String::as_str), Some(TOOL_LABEL));
    assert_eq!(info_calls.len(), 1, "{info_calls:?}");
    assert!(info_calls[0].ends_with(&["info".to_owned(), "output_base".to_owned()]));
    let launches = runner.0.calls.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(launches[0][0], tool.to_string_lossy());
}

#[test]
fn audit_live_asks_for_gitleaks_under_the_name_the_workspace_gives_rules_dx() {
    let runner = UnpinnedRunner(AuditRunner::clean(), dx_process::PinnedVar::Unset);
    let (_, calls, _) = run_unpinned("audit-renamed-tool", &runner, &|harness| {
        let path = harness.workspace.join("MODULE.bazel");
        let module = fs::read_to_string(&path)
            .expect("module")
            .replace("@rules_dx//", "@dx//");
        harness.write_source(
            "MODULE.bazel",
            &format!(
                "{module}bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n"
            ),
        );
        script_bazel(harness, 1, "", "ERROR: stop here\n");
    });
    let want = TOOL_LABEL.replace("@rules_dx//", "@dx//");
    assert!(calls[0].contains(&want), "{want}: {calls:?}");
}

#[test]
pub(super) fn audit_live_failed_gitleaks_download_is_never_clean() {
    let runner = UnpinnedRunner(AuditRunner::clean(), dx_process::PinnedVar::Unset);
    let (reported, _calls, _info_calls) = run_unpinned("audit-no-download", &runner, &|harness| {
        script_bazel(harness, 0, "external/x/gitleaks\n", "");
        script_bazel(harness, 1, "", "ERROR: download failed\n");
        harness.query.script_info("/base");
    });
    assert_eq!(
        reported,
        unresolved_gitleaks(&format!(
            "build of {TOOL_LABEL} failed: exit 1: ERROR: download failed"
        ))
    );
    assert!(runner.0.calls.borrow().is_empty(), "no launch");
}

#[test]
pub(super) fn audit_live_missing_resolved_artifact_fails_closed() {
    let base = dx_test_scratch::tempdir("dx-exec-test-audit-gitleaks-missing-");
    let base_text = base.path().to_string_lossy().into_owned();
    let runner = UnpinnedRunner(AuditRunner::clean(), dx_process::PinnedVar::Unset);
    let (reported, _calls, _info_calls) = run_unpinned("audit-missing-tool", &runner, &|harness| {
        script_bazel(harness, 0, "external/x/gitleaks\n", "");
        script_bazel(harness, 0, "", "");
        harness.query.script_info(&base_text);
    });
    let tool = base.path().join("external").join("x").join("gitleaks");
    assert_eq!(
        reported,
        unresolved_gitleaks(&format!(
            "resolved {} for {TOOL_LABEL}, but no file is there",
            tool.display()
        ))
    );
    assert!(runner.0.calls.borrow().is_empty(), "no launch");
}

#[test]
pub(super) fn audit_live_vuln_findings_fail_and_git_is_incomplete() {
    let runner = AuditRunner::clean();
    let reported = run_reported(&["security"], &runner, &|harness| {
        harness.write_source(
            &format!("cc/private/tools/context/{}", Ecosystem::Cargo.lockfile()),
            "[[package]]\nname = \"git-dep\"\nversion = \"0.1.0\"\nsource = \"git+https://github.com/example/git-dep#abc123\"\n",
        );
        write_npm_locks(harness);
        write_maven_lock(harness);
        write_nuget_lock(harness);
        write_go_mod(harness);
        write_all_empty_advisories(harness);
    });
    assert_eq!(
        reported,
        Reported::failed(
            ErrorCode::AuditFailed,
            "audit security: incomplete assessment: git-dep in cargo comes from the Git repository https://github.com/example/git-dep at abc123\nadvisories cover only registry releases; use a release from the registry, or accept a package you have reviewed: dx security --accept 'package:cargo:git-dep:https://github.com/example/git-dep:abc123' --reason '<reason>' --expires <YYYY-MM-DD>",
            &[]
        )
    );
}

#[test]
pub(super) fn audit_live_npm_pnpm_git_resolution_is_incomplete() {
    let runner = AuditRunner::clean();
    let reported = run_reported(&["security"], &runner, &|harness| {
        write_cargo_lock(harness);
        write_npm_locks(harness);
        harness.write_source(
            Ecosystem::Npm.lockfile(),
            "lockfileVersion: '9.0'\npackages:\n  'git-dep@github:user/repo#abc123':\n    resolution: {repo: 'https://github.com/user/repo.git', commit: abc123}\n",
        );
        write_maven_lock(harness);
        write_nuget_lock(harness);
        write_go_mod(harness);
        write_all_empty_advisories(harness);
    });
    assert_eq!(
        reported,
        Reported::failed(
            ErrorCode::AuditFailed,
            "audit security: incomplete assessment: git-dep in npm comes from the Git repository https://github.com/user/repo.git at abc123\nadvisories cover only registry releases; use a release from the registry, or accept a package you have reviewed: dx security --accept 'package:npm:git-dep:https://github.com/user/repo.git:abc123' --reason '<reason>' --expires <YYYY-MM-DD>",
            &[]
        )
    );
}

#[test]
pub(super) fn audit_live_npm_family_locks_are_assessed_against_the_shared_npm_snapshot() {
    for (scope, rel) in [
        (
            "//javascript/tests/fixtures/adopt_js_ts:app",
            &format!(
                "javascript/tests/fixtures/adopt_js_ts/{}",
                Ecosystem::Npm.lockfile()
            ),
        ),
        (
            "//examples/adopt-polyglot/frontend:frontend",
            &format!("examples/adopt-polyglot/{}", Ecosystem::Npm.lockfile()),
        ),
        (
            &format!("javascript/private/quality/{}", manifest_of(Ecosystem::Npm)),
            &format!("javascript/private/quality/{}", Ecosystem::Npm.lockfile()),
        ),
    ] {
        let runner = AuditRunner::clean();
        let reported = run_reported(&["security", scope], &runner, &|harness| {
            harness.write_source(
                rel,
                "lockfileVersion: '9.0'\n\npackages:\n\n  'react@18.2.0':\n    resolution: {integrity: sha512-abc}\n",
            );
            write_advisory(
                harness,
                "npm",
                r#"[{"id":"GHSA-npm-test-0001","package":"react","versions":">=18.0.0, <18.3.0","severity":"high","fixed":["18.3.0"],"set":"npm"}]"#,
            );
        });
        assert_eq!(
            reported,
            Reported::findings(
                ONE_VULNERABILITY,
                &[(
                    "vuln/GHSA-npm-test-0001",
                    "react@18.2.0 vulnerable to GHSA-npm-test-0001 (severity high; fixed in 18.3.0)"
                )]
            ),
            "{scope}"
        );
    }
}

#[test]
pub(super) fn audit_live_npm_family_locks_are_clean_when_no_advisory_matches() {
    let runner = AuditRunner::clean();
    let reported = run_reported(&["security", "//..."], &runner, &|harness| {
        clean_workspace_with_advisories(harness);
    });
    assert_eq!(reported, Reported::clean(AuditFamily::Security));
}

#[test]
pub(super) fn audit_live_go_advisory_findings_fail_instead_of_empty_clean() {
    let runner = AuditRunner::clean();
    let reported = run_reported(&["security", "//third_party/go:go"], &runner, &|harness| {
        write_go_mod(harness);
        write_advisory(harness, "go", GO_ADVISORY);
    });
    assert_eq!(
        reported,
        Reported::findings(ONE_VULNERABILITY, &[(GO_RULE, GO_FINDING)])
    );
}

#[test]
pub(super) fn audit_live_unmaintained_advisory_fails_the_audit() {
    let unmaintained =
        GO_ADVISORY.replace("\"set\":\"go\"", "\"set\":\"go\",\"kind\":\"unmaintained\"");
    let reported = run_reported(
        &["security", "//third_party/go:go"],
        &AuditRunner::clean(),
        &|harness| {
            write_go_mod(harness);
            write_advisory(harness, "go", &unmaintained);
        },
    );
    assert_eq!(
        reported,
        Reported::findings(
            ONE_VULNERABILITY,
            &[(
                GO_RULE,
                "github.com/google/go-cmp@v0.6.0 has unmaintained advisory GHSA-go-test-0001 (severity high; fixed in v0.7.0)"
            )]
        )
    );
}

pub(super) fn security_exception(
    set: &str,
    package: &str,
    versions: &str,
    expires: &str,
) -> String {
    let mut text = String::from("[[exception]]\nadvisory = \"GHSA-go-test-0001\"\n");
    for (key, value) in [
        ("package", package),
        ("set", set),
        ("versions", versions),
        ("reason", "reviewed"),
        ("expires", expires),
    ] {
        text = format!("{text}{key} = {value:?}\n");
    }
    text
}

fn go_exception(versions: &str, expires: &str) -> String {
    security_exception("go", GO_PACKAGE, versions, expires)
}

fn security_with_go_advisory(security_toml: &str) -> Reported {
    run_reported(
        &["security", "//third_party/go:go"],
        &AuditRunner::clean(),
        &|harness| {
            write_go_mod(harness);
            write_advisory(harness, "go", GO_ADVISORY);
            harness.write_source("security.toml", security_toml);
        },
    )
}

#[test]
pub(super) fn audit_live_security_toml_exempts_only_a_matching_live_finding() {
    let obsolete = ExceptionProblem::Obsolete {
        advisory: "GHSA-go-test-0001".to_owned(),
        package: "other/module".to_owned(),
    };
    let expired = ExceptionProblem::Expired {
        expires: "2000-01-01".to_owned(),
        today: TEST_AUDIT_TODAY.to_owned(),
    };
    for (name, security_toml, expected) in [
        (
            "cover",
            go_exception(">=v0.6.0, <v0.7.0", "2999-01-01"),
            Reported::clean(AuditFamily::Security),
        ),
        (
            "wrong-version",
            go_exception(">=v0.7.0", "2999-01-01"),
            Reported::findings(ONE_VULNERABILITY, &[(GO_RULE, GO_FINDING)]),
        ),
        (
            "wrong-package",
            security_exception("go", "other/module", ">=v0.6.0", "2999-01-01"),
            Reported::failed(
                ErrorCode::AuditFailed,
                &format!("audit security: failed to assess go: {obsolete}"),
                &[(GO_RULE, GO_FINDING)],
            ),
        ),
        (
            "expired",
            go_exception(">=v0.6.0, <v0.7.0", "2000-01-01"),
            Reported::failed(
                ErrorCode::AuditFailed,
                &format!(
                    "audit security: security.toml:1: GHSA-go-test-0001 on {GO_PACKAGE}: {expired}"
                ),
                &[(GO_RULE, GO_FINDING)],
            ),
        ),
    ] {
        assert_eq!(
            security_with_go_advisory(&security_toml),
            expected,
            "{name}"
        );
    }
}

#[test]
pub(super) fn audit_live_security_toml_exceptions_outside_the_scope_stay_unreported() {
    let security_toml = format!(
        "{}{}",
        go_exception(">=v0.6.0, <v0.7.0", "2999-01-01"),
        security_exception("npm", "react", ">=18.0.0", "2999-01-01")
    );
    assert_eq!(
        security_with_go_advisory(&security_toml),
        Reported::clean(AuditFamily::Security)
    );
}

#[test]
pub(super) fn audit_live_invalid_security_toml_fails_without_assessing() {
    let security_toml = "extends = \"base.toml\"\n";
    let problem = dx_audit::exception::load_security(Some(security_toml))
        .expect_err("security.toml with an unknown key is invalid")
        .to_string();
    assert_eq!(
        security_with_go_advisory(security_toml),
        Reported {
            diagnostics: vec![(None, problem.clone())],
            ..Reported::failed(
                ErrorCode::AuditFailed,
                &format!("audit security: {problem}"),
                &[]
            )
        }
    );
}

#[test]
pub(super) fn audit_live_obsolete_security_toml_exception_fails_the_run() {
    let obsolete = security_exception("go", "github.com/spf13/cobra", ">=v1.0.0", "2999-01-01");
    let problem = ExceptionProblem::Obsolete {
        advisory: "GHSA-go-test-0001".to_owned(),
        package: "github.com/spf13/cobra".to_owned(),
    };
    assert_eq!(
        security_with_go_advisory(&obsolete),
        Reported::failed(
            ErrorCode::AuditFailed,
            &format!("audit security: failed to assess go: {problem}"),
            &[(GO_RULE, GO_FINDING)]
        )
    );
}

#[test]
pub(super) fn audit_live_every_whole_workspace_spelling_reports_a_stale_exception() {
    let stale = security_exception("npm", "left-pad", ">=1.0.0", "2999-01-01");
    let run = |scope: &str| {
        run_reported(&["security", scope], &AuditRunner::clean(), &|harness| {
            write_go_mod(harness);
            write_advisory(harness, "go", GO_ADVISORY);
            harness.write_source("security.toml", &stale);
        })
    };
    let whole = run("//...");
    assert_ne!(
        whole,
        run("//third_party/go:go"),
        "only a whole run reports it"
    );
    for scope in ["...", "./...", "//:MODULE.bazel"] {
        assert_eq!(run(scope), whole, "{scope}");
    }
}

#[test]
pub(super) fn audit_live_missing_or_unreadable_advisory_fails_never_empty_clean() {
    for (name, advisory) in [("missing", None), ("unreadable", Some("not json"))] {
        let reported = run_reported_online(
            &["security", "//cc/private/tools/context:hello"],
            &AuditRunner::clean(),
            &|harness| {
                write_cargo_lock(harness);
                if let Some(text) = advisory {
                    write_advisory(harness, "cargo", text);
                }
            },
        );
        assert_eq!(
            reported.without_error_messages(),
            Reported::failed(ErrorCode::AdvisoryRefreshFailed, "", &[]),
            "{name}"
        );
    }
}

#[test]
pub(super) fn audit_live_offline_reads_the_data_on_disk_and_online_asks_again() {
    let serde = r#"[{"id":"RUSTSEC-2020-0001","package":"serde","versions":">=1.0.0","severity":"high","fixed":[],"set":"cargo"}]"#;
    let setup = |harness: &Harness| {
        write_cargo_lock(harness);
        write_cached(harness, "cargo", serde);
    };
    assert_eq!(
        run_reported(
            &["security", "--offline", "//cc/private/tools/context:hello"],
            &AuditRunner::clean(),
            &setup,
        ),
        Reported::findings(
            ONE_VULNERABILITY,
            &[(
                "vuln/RUSTSEC-2020-0001",
                "serde@1.0.100 vulnerable to RUSTSEC-2020-0001 (severity high; no fixed version available)"
            )]
        )
    );
    assert_eq!(
        run_reported_online(
            &["security", "//cc/private/tools/context:hello"],
            &AuditRunner::clean(),
            &setup,
        )
        .without_error_messages(),
        Reported::failed(ErrorCode::AdvisoryRefreshFailed, "", &[])
    );
}

#[test]
pub(super) fn audit_live_license_clean_and_denied() {
    let unknown = |package: &str| {
        (
            "license/UNKNOWN",
            format!("{package} license UNKNOWN denied in distributed"),
        )
    };
    let denied = [
        unknown("github.com/bazelbuild/buildtools@v0.0.0-20250930140053-2eb4fccefb52"),
        unknown("github.com/google/go-cmp@v0.6.0"),
        unknown("github.com/pmezard/go-difflib@v1.0.0"),
        unknown("react@18.2.0"),
    ];
    let denied_refs: Vec<(&str, &str)> = denied
        .iter()
        .map(|(rule, message)| (*rule, message.as_str()))
        .collect();
    assert_eq!(
        run_reported(&["license"], &AuditRunner::clean(), &clean_workspace),
        Reported::findings(
            "audit license: 4 license findings",
            &[
                denied_refs.as_slice(),
                &[(
                    "license/unread-packages",
                    "could not read the registry manifest of react@18.2.0, so its license is not known"
                )]
            ]
            .concat()
        )
    );
    assert_eq!(
        run_reported(
            &["license", "//cc/private/tools/context:hello"],
            &AuditRunner::clean(),
            &write_cargo_license_set,
        ),
        Reported::clean(AuditFamily::License)
    );
}

fn write_junit_exception(harness: &Harness) {
    harness.write_source(
        &format!("third_party/jvm/{}", Ecosystem::Maven.lockfile()),
        r#"{"artifacts": {"junit:junit": {"version": "4.13.2"}}}"#,
    );
    harness.write_source(
        "license.toml",
        "[policy.distributed]\nallow = [\"MIT\"]\nreview = [\"EPL-1.0\"]\ndeny = []\n\n[[exception]]\npackage = \"junit:junit\"\nfamily = \"maven\"\nlicense = \"EPL-1.0\"\nversions = \"4.13.2\"\nreason = \"Test approval.\"\nexpires = \"2999-01-01\"\n\n[[inventory]]\npackage = \"junit:junit\"\nfamily = \"maven\"\nlicense = \"EPL-1.0\"\nversions = \"4.13.2\"\ntext_present = true\n",
    );
}

#[test]
pub(super) fn audit_live_license_exception_expiry_follows_the_audit_date() {
    let today = "3000-01-02";
    let expired = ExceptionProblem::Expired {
        expires: "2999-01-01".to_owned(),
        today: today.to_owned(),
    };
    assert_eq!(
        run_reported_on(
            &["license", "//third_party/jvm:maven_install"],
            &AuditRunner::clean(),
            today,
            &write_junit_exception,
        ),
        Reported::failed(
            ErrorCode::AuditFailed,
            &format!(
                "audit license: license.toml:6: EPL-1.0 for junit:junit in maven: license exception invalid: {expired}"
            ),
            &[(
                "license/EPL-1.0",
                "junit:junit@4.13.2 license EPL-1.0 denied in distributed"
            )]
        )
    );
}

#[test]
pub(super) fn audit_live_license_skips_exceptions_for_sets_outside_the_run() {
    let runner = AuditRunner::clean();
    let reported = run_reported(&["license", "//:demo"], &runner, &|harness| {
        harness.write_source(
            Ecosystem::Npm.lockfile(),
            "lockfileVersion: '9.0'\npackages:\n  react@18.2.0: {}\n",
        );
        write_empty_cargo_lock(harness);
        harness.write_source(
                "license.toml",
                "[policy.distributed]\nallow = [\"MIT\"]\nreview = [\"EPL-1.0\"]\ndeny = []\n\n[[exception]]\npackage = \"junit:junit\"\nfamily = \"maven\"\nlicense = \"EPL-1.0\"\nversions = \"4.13.2\"\nreason = \"Test approval.\"\nexpires = \"2999-01-01\"\n\n[[inventory]]\npackage = \"react\"\nfamily = \"npm\"\nlicense = \"MIT\"\nversions = \"18.2.0\"\ntext_present = true\n",
            );
    });
    assert_eq!(reported, Reported::clean(AuditFamily::License));
}

#[test]
pub(super) fn audit_live_license_per_ecosystem_ids_and_notice_texts() {
    let runner = AuditRunner::clean();
    let reported = run_reported(&["license", "//:demo"], &runner, &|harness| {
        harness.write_source(
            Ecosystem::Npm.lockfile(),
            "lockfileVersion: '9.0'\npackages:\n  react@18.2.0: {}\n",
        );
        write_empty_cargo_lock(harness);
        harness.write_source(
                "license.toml",
                "[policy.distributed]\nallow = [\"MIT\"]\nreview = []\ndeny = []\n\n[[inventory]]\npackage = \"react\"\nfamily = \"npm\"\nlicense = \"MIT\"\nversions = \"18.2.0\"\ntext_present = true\n",
            );
    });
    assert_eq!(reported, Reported::clean(AuditFamily::License));

    let runner_6 = AuditRunner::clean();
    let reported_6 = run_reported(&["license", "//:demo"], &runner_6, &|harness| {
        harness.write_source(
            Ecosystem::Npm.lockfile(),
            "lockfileVersion: '9.0'\npackages:\n  react@18.2.0: {}\n",
        );
        write_empty_cargo_lock(harness);
        write_mit_licenses(harness);
    });
    assert_eq!(
        reported_6,
        Reported::findings(
            ONE_LICENSE_FINDING,
            &[
                (
                    "license/UNKNOWN",
                    "react@18.2.0 license UNKNOWN denied in distributed"
                ),
                (
                    "license/unread-packages",
                    "could not read the registry manifest of react@18.2.0, so its license is not known"
                )
            ]
        )
    );

    let runner_5 = AuditRunner::clean();
    let reported_5 = run_reported(
        &["license", "//third_party/jvm:maven_install"],
        &runner_5,
        &write_junit_exception,
    );
    assert_eq!(reported_5, Reported::clean(AuditFamily::License));

    let runner_4 = AuditRunner::clean();
    let reported_4 = run_reported(
        &["license", "//third_party/dotnet:dotnet"],
        &runner_4,
        &|harness| {
            harness.write_source(
                &format!("third_party/dotnet/{}", Ecosystem::Nuget.lockfile()),
                r#"{"packages": [{"archives": [{"sha256": "00", "type": "zip", "urls": ["https://api.nuget.org/v3-flatcontainer/fsharp.core/10.1.201/fsharp.core.10.1.201.nupkg"]}], "name": "FSharp.Core", "version": "10.1.201"}]}"#,
            );
            harness.write_source(
                "license.toml",
                "[policy.distributed]\nallow = [\"MIT\"]\nreview = []\ndeny = []\n\n[[inventory]]\npackage = \"FSharp.Core\"\nfamily = \"nuget\"\nlicense = \"MIT\"\nversions = \"10.1.201\"\ntext_present = true\n",
            );
        },
    );
    assert_eq!(reported_4, Reported::clean(AuditFamily::License));

    let runner_3 = AuditRunner::clean();
    let reported_3 = run_reported(&["license", "//third_party/go:go"], &runner_3, &|harness| {
        harness.query.stand_inputs(
            "//third_party/go:go",
            &["@@gazelle++go_deps+com_example_hello//:hello"],
        );
        stand_go_builds(
            harness,
            "gazelle++go_deps+",
            &[("example.com/hello", "v1.0.0")],
        );
        harness.write_source(
            &format!("third_party/go/{}", manifest_of(Ecosystem::Go)),
            "module example.com/root\n\ngo 1.24.12\n\nrequire example.com/hello v1.0.0\n",
        );
        harness.write_source(
                "license.toml",
                "[policy.distributed]\nallow = [\"BSD-3-Clause\"]\nreview = []\ndeny = []\n\n[[inventory]]\npackage = \"example.com/hello\"\nfamily = \"go\"\nlicense = \"BSD-3-Clause\"\nversions = \"v1.0.0\"\ntext_present = true\n",
            );
    });
    assert_eq!(reported_3, Reported::clean(AuditFamily::License));

    let runner_2 = AuditRunner::clean();
    let reported_2 = run_reported(&["license", "//third_party/go:go"], &runner_2, &|harness| {
        harness.query.stand_inputs(
            "//third_party/go:go",
            &["@@gazelle++go_deps+com_example_hello//:hello"],
        );
        stand_go_builds(
            harness,
            "gazelle++go_deps+",
            &[("example.com/hello", "v1.0.0")],
        );
        harness.write_source(
            &format!("third_party/go/{}", manifest_of(Ecosystem::Go)),
            "module example.com/root\n\ngo 1.24.12\n\nrequire example.com/hello v1.0.0\n",
        );
        harness.write_source(
                "license.toml",
                "[policy.distributed]\nallow = [\"BSD-3-Clause\"]\nreview = []\ndeny = []\n\n[[inventory]]\npackage = \"example.com/hello\"\nfamily = \"go\"\nlicense = \"BSD-3-Clause\"\nversions = \"v1.0.0\"\n",
            );
    });
    assert_eq!(
        reported_2,
        Reported::findings(
            ONE_LICENSE_FINDING,
            &[(
                "license/missing-notice-text",
                "example.com/hello@v1.0.0 license BSD-3-Clause missing-notice-text in distributed"
            )]
        )
    );
}

#[test]
pub(super) fn audit_live_target_scopes_to_owning_set_only() {
    let runner = AuditRunner::clean();
    let reported = run_reported(&["license", "//third_party/go:go"], &runner, &|harness| {
        write_go_mod(harness);
        harness.write_source(
                "license.toml",
                "[policy.distributed]\nallow = [\"MIT\"]\nreview = []\ndeny = []\n\n[distribution]\ninternal = [\"//third_party/go:go\"]\n",
            );
    });
    assert_eq!(reported, Reported::clean(AuditFamily::License));
    assert_eq!(runner.calls.borrow().len(), 0);
}

fn real_secret_paths(harness: &Harness) -> (Vec<String>, Option<dx_error::DxError>) {
    let tool = dx_testing::env_file("DX_TEST_GITLEAKS");
    let tool_2 = std::path::absolute(tool).expect("absolute gitleaks path");
    let runner = RealGitleaks { tool: tool_2 };
    let bazel = dx_exec_reports::pinned_tool::QueryBazel {
        query_runner: &RealGit,
        workspace: &harness.workspace,
        startup: &[],
    };
    let (findings, incomplete, _) = dx_exec_audit::run_secrets(&dx_exec_audit::SecretsScan {
        bazel: &bazel,
        nonce: 1,
        offline: false,
        pid: process::id(),
        query_runner: &RealGit,
        runner: &runner,
        temp_dir: &harness.temp,
        workspace: &harness.workspace,
    });
    let mut paths: Vec<String> = findings
        .into_iter()
        .filter_map(|finding| finding.path)
        .map(|path| dx_path::posix_str(&path))
        .collect();
    paths.sort();
    paths.dedup();
    (paths, incomplete)
}

#[test]
fn real_gitleaks_skips_git_ignored_paths_but_scans_tracked_and_untracked_files() {
    let token = format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
    let line = format!("token = \"{token}\"\n");
    for own_config in [false, true] {
        let harness = Harness::new(&format!("audit-real-gitleaks-{own_config}"));
        let root = harness.workspace.as_path();
        dx_test_git::init_main(root, root);
        harness.write_source(".gitignore", "ign/\nlocal.env\n");
        harness.write_source("ign/x.txt", &line);
        harness.write_source("ign/kept.txt", &line);
        harness.write_source("local.env", &line);
        harness.write_source("untracked.txt", &line);
        if own_config {
            harness.write_source(
                ".gitleaks.toml",
                "[extend]\nuseDefault = true\n\n[[allowlists]]\ndescription = \"fixtures\"\nregexes = [\"never-matches-anything\"]\n",
            );
        }
        drop(dx_test_git::git_ok(root, root, &["add", ".gitignore"]));
        drop(dx_test_git::git_ok(
            root,
            root,
            &["add", "-f", "ign/kept.txt"],
        ));
        let (paths, incomplete) = real_secret_paths(&harness);
        assert_eq!(incomplete, None, "own_config={own_config}");
        assert_eq!(
            paths,
            vec!["ign/kept.txt".to_owned(), "untracked.txt".to_owned()],
            "own_config={own_config}"
        );
    }
}

#[test]
pub(super) fn audit_live_consumer_with_a_lock_and_no_dependency_sets_is_an_input_error() {
    let runner = AuditRunner::clean();
    let harness = Harness::new("audit-live-no-sets");
    fs::write(
        harness.workspace.join("MODULE.bazel"),
        "module(name = \"app\")\ntool.lock(file = \"//cc/private/tools/context:Cargo.lock\")\n",
    )
    .expect("write MODULE.bazel");
    write_cargo_lock(&harness);
    let invocation =
        args::parse(&["security".to_owned(), "--output=json".to_owned()]).expect("parse");
    let (code, out, _err) = harness.execute_with(&invocation, &runner);
    assert_eq!(
        reported(code, &out).without_error_messages(),
        Reported {
            exit: 2,
            ..Reported::failed(ErrorCode::InvalidArguments, "", &[])
        }
    );
    assert!(runner.calls.borrow().is_empty());
}
