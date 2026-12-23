use dx_testing::CommandExt as _;
use dx_testing::assert_exit_code;
use dx_testing::{env_file, resolve_runfiles};
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::sync::LazyLock;

const FIXTURES: [&str; 3] = ["clean.pkl", "unused.pkl", "two_unused.pkl"];

static FINDINGS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let scratch = dx_test_scratch::tempdir("pkl_lsp_home");
    let classpath = std::env::join_paths([env_file("PKL_LSP_JAR"), env_file("PKL_LSP_NATIVES")])
        .expect("the classpath joins");
    let out = Command::new(env_file("LSP_CHECK"))
        .args([
            "lsp_check",
            "--language-id",
            "pkl",
            "--timeout-ms",
            "30000",
            "--",
        ])
        .arg(env_file("PKL_LSP_JAVA"))
        .arg(format!("-Duser.home={}", scratch.path().display()))
        .arg("-cp")
        .arg(classpath)
        .arg("org.pkl.lsp.cli.Main")
        .arg("--")
        .args(FIXTURES.map(path))
        .run_output()
        .unwrap_or_else(|error| panic!("spawn: {error}"));
    assert_exit_code(&out, 1);
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON finding"))
        .collect()
});

fn path(fixture: &str) -> PathBuf {
    resolve_runfiles(&format!("_main/java/tests/{fixture}"))
}

fn findings(fixture: &str) -> Vec<String> {
    let file = path(fixture);
    let mut found: Vec<String> = FINDINGS
        .iter()
        .filter(|finding| finding["file"] == *file.to_string_lossy())
        .map(|finding| {
            format!(
                "{}:{}: {}",
                finding["line"], finding["col"], finding["message"]
            )
        })
        .collect();
    found.sort();
    found
}

#[test]
fn clean_file_has_no_diagnostics() {
    assert_eq!(findings("clean.pkl"), Vec::<String>::new());
    assert_eq!(
        FINDINGS.len(),
        findings("unused.pkl").len() + findings("two_unused.pkl").len()
    );
}

#[test]
fn unused_local_is_reported_on_its_line() {
    assert_eq!(findings("unused.pkl"), ["2:8: \"Unused property\""]);
}

#[test]
fn the_first_answer_for_a_file_holds_all_its_diagnostics() {
    assert_eq!(
        findings("two_unused.pkl"),
        ["2:7: \"Unused property\"", "4:7: \"Unused property\""]
    );
}
