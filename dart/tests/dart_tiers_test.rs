#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Reads the real Dart tier files and the pinned analyzer's own lint list, and compares exact rule sets.
//!
//! Strict is "every lint of the pinned analyzer minus the documented exclusions", so an SDK
//! upgrade that adds a lint fails here until the lint is picked up or excluded with a reason.
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use dx_testing::{env_file, resolve_runfiles};
use serde_json::{Value, json};

type Set = BTreeSet<String>;

/// Lints strict leaves out. The pinned analyzer reports each one as `incompatible_lint` next to a strict lint.
const EXCLUDED: &[(&str, &str)] = &[
    (
        "avoid_final_parameters",
        "contradicts prefer_final_parameters",
    ),
    (
        "always_specify_types",
        "contradicts avoid_types_on_closure_parameters and the omit_obvious_* lints",
    ),
    (
        "always_use_package_imports",
        "contradicts prefer_relative_imports",
    ),
    (
        "omit_local_variable_types",
        "contradicts specify_nonobvious_local_variable_types",
    ),
    (
        "omit_obvious_property_types",
        "contradicts type_annotate_public_apis",
    ),
    ("prefer_double_quotes", "contradicts prefer_single_quotes"),
    (
        "unnecessary_final",
        "contradicts prefer_final_in_for_each and prefer_final_locals",
    ),
];

/// Lints strict leaves out because the language needs what they forbid.
const UNSATISFIABLE: &[(&str, &str)] = &[(
    "do_not_use_environment",
    "compile-time defines are only readable through fromEnvironment, which the dart rules expose as `defines`",
)];

/// Lints strict leaves out because they are another codebase's house style or fight an idiom.
const DROPPED: &[(&str, &str)] = &[
    (
        "one_member_abstracts",
        "bans ordinary interfaces; a one-method interface is often the right type",
    ),
    (
        "diagnostic_describe_all_properties",
        "Flutter's own framework convention, not a rule for application code",
    ),
    ("flutter_style_todos", "another codebase's TODO format"),
];

/// Lints that standard must not carry: style lints and lints that do not point at a bug.
const STYLE_ONLY: &[&str] = &[
    "avoid_slow_async_io",
    "implicit_call_tearoffs",
    "noop_primitive_operations",
    "unnecessary_null_in_if_null_operators",
    "prefer_void_to_null",
    "annotate_overrides",
    "prefer_single_quotes",
    "public_member_api_docs",
    "sort_constructors_first",
    "prefer_final_locals",
    "lines_longer_than_80_chars",
    "prefer_const_constructors",
];

const OPTIONS_PROJECT: &str = "name: tiers\nenvironment:\n  sdk: ^3.0.0\n";

const STYLE_DIRTY: &str =
    "/// Doc.\nlibrary;\n\n/// Doc.\nString greet(String name) {\n  return \"hi $name\";\n}\n";

const BUG_DIRTY: &str = "/// Doc.\nlibrary;\n\n/// Doc.\nFuture<void> work() async {}\n\n/// Doc.\nFuture<void> run() async {\n  work();\n}\n";

const CAST_DIRTY: &str = "/// Doc.\nlibrary;\n\n/// Doc.\nint first(List<dynamic> items) {\n  final int value = items.first;\n  return value;\n}\n";

fn tier_text(file: &str) -> String {
    let path = resolve_runfiles(&format!("_main/core/quality/tiers/dart/{file}"));
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{file}: {error}"))
}

fn tier_rules(file: &str) -> Vec<String> {
    let document: yaml_serde::Value =
        yaml_serde::from_str(&tier_text(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
    document["linter"]["rules"]
        .as_sequence()
        .unwrap_or_else(|| panic!("{file}: linter.rules is not a list"))
        .iter()
        .map(|rule| {
            rule.as_str()
                .unwrap_or_else(|| panic!("{file}: rule is not a string"))
                .to_owned()
        })
        .collect()
}

fn unique(rules: Vec<String>, what: &str) -> Set {
    let count = rules.len();
    let set: Set = rules.into_iter().collect();
    assert_eq!(set.len(), count, "{what} lists a rule twice");
    set
}

fn strings(list: &[&str]) -> Set {
    list.iter().map(|rule| (*rule).to_owned()).collect()
}

fn diff(left: &Set, right: &Set) -> Vec<String> {
    left.difference(right).cloned().collect()
}

struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    fn start(dart: &Path) -> Self {
        let mut child = Command::new(dart)
            .env_clear()
            .env("DART_SUPPRESS_ANALYTICS", "true")
            .args(["--suppress-analytics", "language-server"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn dart language-server");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        Self {
            child,
            stdin,
            stdout,
        }
    }

    fn send(&mut self, message: &Value) {
        let body = message.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).expect("send");
        self.stdin.flush().expect("flush");
    }

    fn receive(&mut self) -> Value {
        let mut length = 0_usize;
        loop {
            let mut line = String::new();
            let read = self.stdout.read_line(&mut line).expect("read header");
            assert!(read > 0, "language server closed its output");
            let line = line.trim();
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.strip_prefix("Content-Length:") {
                length = value.trim().parse().expect("content length");
            }
        }
        let mut body = vec![0_u8; length];
        self.stdout.read_exact(&mut body).expect("read body");
        serde_json::from_slice(&body).expect("json body")
    }

    fn request(&mut self, id: u64, method: &str, params: &Value) -> Value {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.receive();
            if message.get("method").is_some() {
                if let Some(request_id) = message.get("id") {
                    self.send(&json!({"jsonrpc": "2.0", "id": request_id, "result": null}));
                }
            } else if message["id"] == id {
                return message;
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.child.kill());
        drop(self.child.wait());
    }
}

fn scratch(name: &str) -> PathBuf {
    let tmp = std::env::var("TEST_TMPDIR").unwrap_or_else(|_| "/tmp".into());
    let root = PathBuf::from(tmp).join(format!("dart_tiers_{}_{name}", std::process::id()));
    std::fs::create_dir_all(root.join("lib")).expect("mkdir");
    let root = std::fs::canonicalize(root).expect("canonicalize");
    dx_testing::without_verbatim(&root)
}

fn project(name: &str, options: &str, source: &str) -> PathBuf {
    let root = scratch(name);
    std::fs::write(root.join("pubspec.yaml"), OPTIONS_PROJECT).expect("pubspec");
    std::fs::write(root.join("analysis_options.yaml"), options).expect("options");
    std::fs::write(root.join("lib").join("a.dart"), source).expect("source");
    root
}

fn file_uri(path: &Path) -> String {
    format!("file://{}", path.to_string_lossy().replace('\\', "/"))
}

/// Every lint name the pinned analyzer offers when completing `linter: rules:` in an options file.
fn analyzer_lints() -> Set {
    let root = project("lints", "linter:\n  rules:\n    - \n", "void main() {}\n");
    let root_uri = file_uri(&root);
    let options_uri = format!("{root_uri}/analysis_options.yaml");
    let mut server = Server::start(&env_file("DART"));
    server.request(
        1,
        "initialize",
        &json!({
            "processId": null,
            "rootUri": root_uri,
            "capabilities": {},
            "workspaceFolders": [{"uri": root_uri, "name": "tiers"}],
        }),
    );
    server.send(&json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
    server.send(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {"textDocument": {
            "uri": options_uri,
            "languageId": "yaml",
            "version": 1,
            "text": "linter:\n  rules:\n    - \n",
        }},
    }));
    let reply = server.request(
        2,
        "textDocument/completion",
        &json!({
            "textDocument": {"uri": options_uri},
            "position": {"line": 2, "character": 6},
        }),
    );
    let result = &reply["result"];
    let items = result.get("items").unwrap_or(result);
    items
        .as_array()
        .unwrap_or_else(|| panic!("no completion items: {reply}"))
        .iter()
        .map(|item| item["label"].as_str().expect("label").to_owned())
        .collect()
}

fn analyze(root: &Path) -> Vec<Value> {
    let out = Command::new(env_file("DART"))
        .env_clear()
        .env("DART_SUPPRESS_ANALYTICS", "true")
        .args(["--suppress-analytics", "analyze", "--format=json"])
        .arg(format!("--cache={}", root.join(".cache").display()))
        .arg(root)
        .output()
        .expect("spawn dart analyze");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|error| {
        panic!(
            "json: {error}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    report["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .clone()
}

fn codes(diagnostics: &[Value]) -> Set {
    diagnostics
        .iter()
        .map(|d| d["code"].as_str().expect("code").to_owned())
        .collect()
}

fn options(tier: &str, extra: &[&str]) -> String {
    let mut text = tier_text(tier);
    for rule in extra {
        text.push_str(&format!("    - {rule}\n"));
    }
    text
}

#[test]
fn strict_is_every_lint_of_the_pinned_analyzer_minus_the_documented_exclusions() {
    let all = analyzer_lints();
    assert!(all.len() > 200, "read only {} lints", all.len());
    let excluded: Set = EXCLUDED
        .iter()
        .chain(UNSATISFIABLE)
        .chain(DROPPED)
        .map(|(rule, _)| (*rule).to_owned())
        .collect();
    let strict = unique(tier_rules("strict.yaml"), "strict");
    assert_eq!(
        diff(&excluded, &all),
        Vec::<String>::new(),
        "excluded lints the analyzer lacks"
    );
    assert_eq!(
        diff(&all, &strict),
        diff(&excluded, &Set::new()),
        "strict misses lints"
    );
    assert_eq!(
        diff(&strict, &all),
        Vec::<String>::new(),
        "strict lists unknown lints"
    );
}

#[test]
fn strict_turns_on_every_language_mode() {
    let document: yaml_serde::Value =
        yaml_serde::from_str(&tier_text("strict.yaml")).expect("strict.yaml parses");
    for mode in ["strict-casts", "strict-inference", "strict-raw-types"] {
        assert_eq!(
            document["analyzer"]["language"][mode].as_bool(),
            Some(true),
            "{mode}"
        );
    }
}

#[test]
fn strict_has_no_incompatible_lints() {
    let root = project(
        "compatible",
        &options("strict.yaml", &[]),
        "void main() {}\n",
    );
    let found = codes(&analyze(&root));
    for code in ["incompatible_lint", "undefined_lint"] {
        assert!(!found.contains(code), "strict reports {code}: {found:?}");
    }
}

#[test]
fn every_exclusion_is_incompatible_with_a_strict_lint() {
    for (rule, reason) in EXCLUDED {
        let root = project(
            &format!("exclusion_{rule}"),
            &options("strict.yaml", &[rule]),
            "void main() {}\n",
        );
        assert!(
            codes(&analyze(&root)).contains("incompatible_lint"),
            "{rule} does not conflict with strict ({reason})"
        );
    }
}

#[test]
fn standard_is_a_subset_of_strict_without_the_listed_non_bug_lints() {
    let all = analyzer_lints();
    let standard = unique(tier_rules("standard.yaml"), "standard");
    let strict = unique(tier_rules("strict.yaml"), "strict");
    assert_eq!(
        diff(&standard, &all),
        Vec::<String>::new(),
        "standard lists unknown lints"
    );
    assert_eq!(
        diff(&standard, &strict),
        Vec::<String>::new(),
        "standard is not inside strict"
    );
    assert!(standard.len() < strict.len());
    assert_eq!(
        standard.intersection(&strings(STYLE_ONLY)).count(),
        0,
        "standard carries lints that are not bugs"
    );
    let document: yaml_serde::Value =
        yaml_serde::from_str(&tier_text("standard.yaml")).expect("standard.yaml parses");
    assert!(document.get("analyzer").is_none());
}

#[test]
fn style_dirty_source_fails_strict_and_passes_standard() {
    let strict = codes(&analyze(&project(
        "style_strict",
        &options("strict.yaml", &[]),
        STYLE_DIRTY,
    )));
    assert!(strict.contains("prefer_single_quotes"), "{strict:?}");
    assert!(
        strict.contains("prefer_expression_function_bodies"),
        "{strict:?}"
    );
    let standard = analyze(&project(
        "style_standard",
        &options("standard.yaml", &[]),
        STYLE_DIRTY,
    ));
    assert!(standard.is_empty(), "{standard:?}");
}

#[test]
fn bug_dirty_source_fails_both_tiers() {
    for tier in ["standard.yaml", "strict.yaml"] {
        let found = codes(&analyze(&project(
            &format!("bug_{tier}"),
            &options(tier, &[]),
            BUG_DIRTY,
        )));
        assert!(found.contains("unawaited_futures"), "{tier}: {found:?}");
    }
}

#[test]
fn implicit_downcast_fails_only_strict() {
    let strict = analyze(&project(
        "cast_strict",
        &options("strict.yaml", &[]),
        CAST_DIRTY,
    ));
    assert!(codes(&strict).contains("invalid_assignment"), "{strict:?}");
    let standard = analyze(&project(
        "cast_standard",
        &options("standard.yaml", &[]),
        CAST_DIRTY,
    ));
    assert!(
        !codes(&standard).contains("invalid_assignment"),
        "{standard:?}"
    );
}
