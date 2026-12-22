use dx_testing::CommandExt as _;
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

use dx_test_scratch::{KillOnDrop, TempDir};
use dx_testing::{env_file, resolve_runfiles};
use serde_json::{Value, json};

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

const DEPRECATED: &[(&str, &str)] = &[
    (
        "avoid_null_checks_in_equality_operators",
        "deprecated in Dart 3.11, replaced by the non_nullable_equals_parameter warning",
    ),
    (
        "avoid_private_typedef_functions",
        "deprecated in Dart 3.13, a private typedef can make code more readable",
    ),
    (
        "prefer_final_parameters",
        "deprecated in Dart 3.11, `final` on a parameter is an error with primary constructors",
    ),
    (
        "unnecessary_await_in_return",
        "deprecated in Dart 3.13, following it can lead to unexpected errors",
    ),
    (
        "use_if_null_to_convert_nulls_to_bools",
        "deprecated in Dart 3.11",
    ),
];

const UNSATISFIABLE: &[(&str, &str)] = &[(
    "do_not_use_environment",
    "compile-time defines are only readable through fromEnvironment, which the dart rules expose as `defines`",
)];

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
    _child: KillOnDrop,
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
            _child: KillOnDrop::new(child),
            stdin,
            stdout,
        }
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

fn scratch(name: &str) -> (TempDir, PathBuf) {
    let (dir, root) = dx_testing::canonical_tempdir(&format!("dart_config_{name}"));
    fs::create_dir_all(root.join("lib")).expect("mkdir");
    (dir, root)
}

fn project(name: &str, options: &str, source: &str) -> (TempDir, PathBuf) {
    let (dir, root) = scratch(name);
    fs::write(root.join("pubspec.yaml"), OPTIONS_PROJECT).expect("pubspec");
    fs::write(root.join("analysis_options.yaml"), options).expect("options");
    fs::write(root.join("lib").join("a.dart"), source).expect("source");
    (dir, root)
}

fn file_uri(path: &Path) -> String {
    dx_path::uri(path).expect("uri")
}

fn analyzer_lints() -> Set {
    let (_scratch, root) = project("lints", "linter:\n  rules:\n    - \n", "void main() {}\n");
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
        .run_output()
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
    let all = analyzer_lints();
    assert!(!all.is_empty(), "read no analyzer lints");
    let excluded: Set = EXCLUDED
        .iter()
        .chain(DEPRECATED)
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
    let (_scratch, root) = project("compatible", &options(&[]), "void main() {}\n");
    let found = codes(&analyze(&root));
    for code in ["incompatible_lint", "undefined_lint"] {
        assert!(
            !found.contains(code),
            "the config reports {code}: {found:?}"
        );
    }
}

#[test]
fn every_exclusion_is_incompatible_with_a_config_lint() {
    dx_testing::for_each_parallel(EXCLUDED, |&(rule, reason)| {
        let (_scratch, root) = project(
            &format!("exclusion_{rule}"),
            &options(&[rule]),
            "void main() {}\n",
        );
        assert!(
            codes(&analyze(&root)).contains("incompatible_lint"),
            "{rule} does not conflict with the config ({reason})"
        );
    });
}

#[test]
fn config_reports_style_bugs_and_implicit_downcasts() {
    let cases = [
        ("style_quotes", STYLE_DIRTY, "prefer_single_quotes"),
        (
            "style_bodies",
            STYLE_DIRTY,
            "prefer_expression_function_bodies",
        ),
        ("bug", BUG_DIRTY, "unawaited_futures"),
        ("cast", CAST_DIRTY, "invalid_assignment"),
    ];
    dx_testing::for_each_parallel(&cases, |&(name, source, code)| {
        let (_scratch, root) = project(name, &options(&[]), source);
        let found = codes(&analyze(&root));
        assert!(found.contains(code), "{code}: {found:?}");
    });
}
