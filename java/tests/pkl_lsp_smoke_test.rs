use dx_testing::CommandExt as _;
use dx_testing::assert_exit_code;
use dx_testing::{env_file, resolve_runfiles};
use serde_json::Value;
use std::process::{Command, Output};

fn run(fixture: &str) -> Output {
    let scratch = dx_test_scratch::tempdir(&format!("home_{fixture}"));
    let tmp = scratch.path();
    let file = resolve_runfiles(&format!("_main/java/tests/{fixture}"));
    let classpath = std::env::join_paths([env_file("PKL_LSP_JAR"), env_file("PKL_LSP_NATIVES")])
        .expect("the classpath joins");
    Command::new(env_file("LSP_CHECK"))
        .args([
            "lsp_check",
            "--language-id",
            "pkl",
            "--timeout-ms",
            "30000",
            "--",
        ])
        .arg(env_file("PKL_LSP_JAVA"))
        .arg(format!("-Duser.home={}", tmp.display()))
        .arg("-cp")
        .arg(classpath)
        .arg("org.pkl.lsp.cli.Main")
        .arg("--")
        .arg(file)
        .run_output()
        .unwrap_or_else(|error| panic!("spawn: {error}"))
}

#[test]
fn clean_file_has_no_diagnostics() {
    let out = run("clean.pkl");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_exit_code(&out, 0);
    assert_eq!(stdout.trim(), "");
}

#[test]
fn unused_local_is_reported_on_its_line() {
    let out = run("unused.pkl");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_exit_code(&out, 1);
    assert!(stdout.contains("\"line\":2"), "{stdout}");
}

#[test]
fn the_first_answer_for_a_file_holds_all_its_diagnostics() {
    let out = run("two_unused.pkl");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_exit_code(&out, 1);
    let mut found: Vec<String> = stdout
        .lines()
        .map(|line| {
            let finding: Value = serde_json::from_str(line).expect("a JSON finding");
            format!(
                "{}:{}: {}",
                finding["line"], finding["col"], finding["message"]
            )
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        ["2:7: \"Unused property\"", "4:7: \"Unused property\""]
    );
}
