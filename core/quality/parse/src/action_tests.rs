use super::*;
use serde_json::{Value, json};

const CLIPPY: &str = r#"{"$message_type":"diagnostic","message":"length comparison to zero","code":{"code":"clippy::len_zero","explanation":null},"level":"warning","spans":[{"file_name":"a.rs","byte_start":8,"byte_end":20,"line_start":1,"line_end":1,"column_start":9,"column_end":21,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[{"message":"use is_empty","code":null,"level":"help","spans":[{"file_name":"a.rs","byte_start":8,"byte_end":20,"line_start":1,"line_end":1,"column_start":9,"column_end":21,"is_primary":true,"text":[],"label":null,"suggested_replacement":"!v.is_empty()","suggestion_applicability":"MachineApplicable","expansion":null}],"children":[],"rendered":null}],"rendered":null}"#;

fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn group(root: &Path, output: &str, tool: &str, edit: impl FnOnce(&mut Value)) -> [String; 3] {
    let text = |name: &str| root.join(name).to_str().unwrap().to_owned();
    let mut doc = json!({
        "schema_version": 1i32,
        "producer": format!("//pkg:{output}"),
        "capability": "typecheck",
        "scratch_parent": text("scratch"),
        "stages": [{"tool": tool, "classes": ["rust"], "sources": ["a.rs"]}],
        "sources": [{"workspace": "a.rs", "exec": text("a.rs")}],
        "tools": {tool: {"binary": null, "files": [], "env": [], "upstream": [text("up.log")]}},
    });
    edit(&mut doc);
    ["--output".to_owned(), text(output), format!("--json={doc}")]
}

fn workspace(source: &str, log: &str) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("upstream");
    fs::write(dir.path().join("a.rs"), source).unwrap();
    fs::write(dir.path().join("up.log"), log).unwrap();
    fs::create_dir_all(dir.path().join("scratch")).unwrap();
    dir
}

fn result(root: &Path, output: &str) -> QualityResult {
    quality_result::decode_validated(&fs::read(root.join(output)).unwrap()).unwrap()
}

#[test]
fn cli_writes_one_result_per_request_and_fails_on_an_unreadable_source() {
    let dir = workspace("fn main() {}\n", "");
    let root = dir.path();
    let plain = |output: &str| group(root, output, "rustc", |_doc| ());
    assert_eq!(
        parse_cli(&[plain("one.pb"), plain("two.pb")].concat()),
        0i32
    );
    assert_eq!(result(root, "one.pb").producer, "//pkg:one.pb");
    assert_eq!(result(root, "two.pb").producer, "//pkg:two.pb");
    let absent = group(root, "bad.pb", "rustc", |doc| {
        doc["sources"][0]["exec"] = json!(root.join("absent.rs").to_str().unwrap());
    });
    assert_eq!(parse_cli(&[plain("good.pb"), absent].concat()), 1i32);
    assert!(!root.join("bad.pb").exists());
}

#[test]
fn clippy_suggestions_become_edits_and_hide_the_findings_they_fix() {
    let risky = CLIPPY.replace("MachineApplicable", "MaybeIncorrect");
    for (log, unsafe_fixes, fixed) in [
        (CLIPPY, false, true),
        (&risky, false, false),
        (&risky, true, true),
    ] {
        let dir = workspace("let y = v.len() == 0;\n", log);
        let args = group(dir.path(), "out.pb", "clippy", |doc| {
            doc["capability"] = json!("lint");
            doc["unsafe_fixes"] = json!(unsafe_fixes);
        });
        parse_args(&args).unwrap();
        let found = result(dir.path(), "out.pb");
        let edits: Vec<&[u8]> = found
            .replacements
            .iter()
            .flat_map(|item| &item.edits)
            .map(|edit| &*edit.replacement)
            .collect();
        assert_eq!(found.initial_diagnostics.len(), 1);
        assert_eq!(found.initial_diagnostics[0].fixable, fixed);
        assert_eq!(found.terminal_diagnostics.is_empty(), fixed);
        assert_eq!(edits.len(), usize::from(fixed));
        assert!(edits.iter().all(|edit| *edit == b"!v.is_empty()"));
    }
}

#[test]
fn a_path_below_the_scratch_root_is_shown_relative_with_forward_slashes() {
    for (root, message, shown) in [
        (
            r"D:\s\dx-a",
            r"D:\s\dx-a\pkg\sub\c.tsx:5:3",
            "pkg/sub/c.tsx:5:3",
        ),
        (
            r"D:\s\dx-a",
            r"'D:\s\dx-a\pkg\c.ts' matches \d+, not D:\s\dx-a\b\d.ts",
            r"'pkg/c.ts' matches \d+, not b/d.ts",
        ),
        (
            r"D:\s\dx-a",
            r"in D:\s\dx-a and D:\s\dx-ab\c.ts",
            r"in . and D:\s\dx-ab\c.ts",
        ),
        (
            "/s/dx-a",
            r"/s/dx-a/pkg/c.ts matches \d+",
            r"pkg/c.ts matches \d+",
        ),
    ] {
        assert_eq!(without_scratch_roots(message, &owned(&[root])), shown);
    }
}

#[test]
fn a_request_without_readable_upstream_diagnostics_is_refused() {
    let dir = workspace("fn main() {}\n", "");
    let root = dir.path();
    let spawning = group(root, "out.pb", "taplo", |doc| {
        doc["capability"] = json!("format");
        doc["tools"]["taplo"]["binary"] = json!("external/taplo/taplo");
        doc["tools"]["taplo"]["upstream"] = json!([]);
    });
    let missing = group(root, "out.pb", "rustc", |doc| {
        doc["tools"]["rustc"]["upstream"] = json!([root.join("absent").to_str().unwrap()]);
    });
    for (args, message) in [
        (spawning, "taplo format needs a tool process"),
        (missing, "upstream diagnostics: "),
    ] {
        let error = parse_args(&args).expect_err(message);
        assert!(error.contains(message), "{error}");
        assert!(!root.join("out.pb").exists());
    }
}

#[test]
fn a_malformed_param_file_is_refused_with_its_mistake() {
    for (argv, message) in [
        (&["--request", "r.json"][..], "unknown argument --request"),
        (&["--output", "o.pb"], "missing --capture"),
        (
            &["--output", "o.pb", "--capture", "c.json"],
            "missing --parse-plan",
        ),
        (
            &["--output", "o.pb", "--json={not json"],
            "invalid request: ",
        ),
        (&["--output", "o.pb", "--list=a"], "invalid request: "),
        (
            &["--output", "o.pb", "--json={}", "--capture", "c.json"],
            "--capture given with a request",
        ),
        (
            &["--output", "o.pb", "--json={}", "--parse-plan", "p.json"],
            "--parse-plan given with a request",
        ),
    ] {
        let error = parse_args(&owned(argv)).expect_err("a malformed param file fails");
        assert!(error.starts_with(message), "{argv:?}: {error}");
    }
}
