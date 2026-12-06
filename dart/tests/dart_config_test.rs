#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Reads the shipped Dart config and the pinned analyzer's own lint list, and compares exact rule sets.
//!
//! The config is "every lint of the pinned analyzer minus the documented exclusions", so an SDK
//! upgrade that adds a lint fails here until the lint is picked up or excluded with a reason.
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use dx_testing::{env_file, resolve_runfiles};
use serde_json::{Value, json};

/// Lints the config leaves out. The pinned analyzer reports each one as `incompatible_lint` next to a config lint.
const EXCLUDED: &[(&str, &str)] = &[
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

/// Lints the pinned SDK deprecates; the analyzer warns about any config that names one.
const DEPRECATED: &[&str] = &[
    "avoid_null_checks_in_equality_operators",
    "avoid_private_typedef_functions",
    "prefer_final_parameters",
    "unnecessary_await_in_return",
    "use_if_null_to_convert_nulls_to_bools",
];

/// Lints the config leaves out because the language needs what they forbid.
const UNSATISFIABLE: &[(&str, &str)] = &[(
    "do_not_use_environment",
    "compile-time defines are only readable through fromEnvironment, which the dart rules expose as `defines`",
)];

/// Lints the config leaves out because they are another codebase's house style or fight an idiom.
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

const OPTIONS_PROJECT: &str = "name: config\nenvironment:\n  sdk: ^3.0.0\n";

const STYLE_DIRTY: &str =
    "/// Doc.\nlibrary;\n\n/// Doc.\nString greet(String name) {\n  return \"hi $name\";\n}\n";

const BUG_DIRTY: &str = "/// Doc.\nlibrary;\n\n/// Doc.\nFuture<void> work() async {}\n\n/// Doc.\nFuture<void> run() async {\n  work();\n}\n";

const CAST_DIRTY: &str = "/// Doc.\nlibrary;\n\n/// Doc.\nint first(List<dynamic> items) {\n  final int value = items.first;\n  return value;\n}\n";

type Set = BTreeSet<String>;

struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    fn receive(&mut self) -> Value {
        let mut length = 0usize;
        loop {
            let mut line = String::new();
            let read = self.stdout.read_line(&mut line).expect("read header");
            assert!(read > 0, "language server closed its output");
            let trimmed = line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some(value) = trimmed.strip_prefix("Content-Length:") {
                length = value.trim().parse().expect("content length");
            }
        }
        let mut body = vec![0u8; length];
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

    fn send(&mut self, message: &Value) {
        let body = message.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).expect("send");
        self.stdin.flush().expect("flush");
    }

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
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.child.kill());
        drop(self.child.wait());
    }
}

fn config_text() -> String {
    let path = resolve_runfiles("_main/core/quality/configs/dart/config.yaml");
    fs::read_to_string(&path).expect("the dart config is readable")
}

fn config_document() -> yaml_serde::Value {
    yaml_serde::from_str(&config_text()).expect("the dart config parses")
}

fn config_rules() -> Vec<String> {
    config_document()["linter"]["rules"]
        .as_sequence()
        .expect("linter.rules is a list")
        .iter()
        .map(|rule| rule.as_str().expect("rule is a string").to_owned())
        .collect()
}

fn unique(rules: Vec<String>, what: &str) -> Set {
    let count = rules.len();
    let set: Set = rules.into_iter().collect();
    assert_eq!(set.len(), count, "{what} lists a rule twice");
    set
}

fn diff(left: &Set, right: &Set) -> Vec<String> {
    left.difference(right).cloned().collect()
}

fn scratch(name: &str) -> PathBuf {
    let tmp = env::var("TEST_TMPDIR").unwrap_or_else(|_| "/tmp".into());
    let root = PathBuf::from(tmp).join(format!("dart_config_{}_{name}", process::id()));
    fs::create_dir_all(root.join("lib")).expect("mkdir");
    let canonical = fs::canonicalize(root).expect("canonicalize");
    dx_testing::without_verbatim(&canonical)
}

fn project(name: &str, options: &str, source: &str) -> PathBuf {
    let root = scratch(name);
    fs::write(root.join("pubspec.yaml"), OPTIONS_PROJECT).expect("pubspec");
    fs::write(root.join("analysis_options.yaml"), options).expect("options");
    fs::write(root.join("lib").join("a.dart"), source).expect("source");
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
    let _unused1 = server.request(
        1,
        "initialize",
        &json!({
            "processId": null,
            "rootUri": root_uri,
            "capabilities": {},
            "workspaceFolders": [{"uri": root_uri, "name": "config"}],
        }),
    );
    server.send(&json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
    server.send(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {"textDocument": {
            "uri": options_uri,
            "languageId": "yaml",
            "version": 1i32,
            "text": "linter:\n  rules:\n    - \n",
        }},
    }));
    let reply = server.request(
        2,
        "textDocument/completion",
        &json!({
            "textDocument": {"uri": options_uri},
            "position": {"line": 2i32, "character": 6i32},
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
        .map(|dir| dir["code"].as_str().expect("code").to_owned())
        .collect()
}

fn options(extra: &[&str]) -> String {
    let mut text = config_text();
    for rule in extra {
        text.push_str(&["    - ", *rule, "\n"].concat());
    }
    text
}

#[test]
fn config_is_every_lint_of_the_pinned_analyzer_minus_the_documented_exclusions() {
    let mut all = analyzer_lints();
    all.retain(|lint| !DEPRECATED.contains(&lint.as_str()));
    assert!(all.len() > 200, "read only {} lints", all.len());
    let excluded: Set = EXCLUDED
        .iter()
        .chain(UNSATISFIABLE)
        .chain(DROPPED)
        .map(|&(rule, _)| rule.to_owned())
        .collect();
    let config = unique(config_rules(), "the config");
    assert_eq!(
        diff(&excluded, &all),
        Vec::<String>::new(),
        "excluded lints the analyzer lacks"
    );
    assert_eq!(
        diff(&all, &config),
        diff(&excluded, &Set::new()),
        "the config misses lints"
    );
    assert_eq!(
        diff(&config, &all),
        Vec::<String>::new(),
        "the config lists unknown lints"
    );
}

#[test]
fn config_turns_on_every_language_mode() {
    let document = config_document();
    for mode in ["strict-casts", "strict-inference", "strict-raw-types"] {
        assert_eq!(
            document["analyzer"]["language"][mode].as_bool(),
            Some(true),
            "{mode}"
        );
    }
}

#[test]
fn config_has_no_incompatible_lints() {
    let root = project("compatible", &options(&[]), "void main() {}\n");
    let found = codes(&analyze(&root));
    for code in [
        "incompatible_lint",
        "undefined_lint",
        "deprecated_lint",
        "removed_lint",
    ] {
        assert!(
            !found.contains(code),
            "the config reports {code}: {found:?}"
        );
    }
}

#[test]
fn every_exclusion_is_incompatible_with_a_config_lint() {
    for &(rule, reason) in EXCLUDED {
        let root = project(
            &format!("exclusion_{rule}"),
            &options(&[rule]),
            "void main() {}\n",
        );
        assert!(
            codes(&analyze(&root)).contains("incompatible_lint"),
            "{rule} does not conflict with the config ({reason})"
        );
    }
}

#[test]
fn config_reports_style_bugs_and_implicit_downcasts() {
    for (name, source, code) in [
        ("style_quotes", STYLE_DIRTY, "prefer_single_quotes"),
        (
            "style_bodies",
            STYLE_DIRTY,
            "prefer_expression_function_bodies",
        ),
        ("bug", BUG_DIRTY, "unawaited_futures"),
        ("cast", CAST_DIRTY, "invalid_assignment"),
    ] {
        let found = codes(&analyze(&project(name, &options(&[]), source)));
        assert!(found.contains(code), "{code}: {found:?}");
    }
}
