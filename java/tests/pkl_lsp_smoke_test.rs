use dx_testing::CommandExt as _;
use dx_testing::{env_file, resolve_runfiles, scratch_dir};
use std::process::{Command, Output};

fn run(fixture: &str) -> Output {
    let tmp = scratch_dir(&format!("home_{fixture}"));
    let file = resolve_runfiles(&format!("_main/java/tests/{fixture}"));
    Command::new(env_file("LSP_CHECK"))
        .args(["--language-id", "pkl", "--timeout-ms", "30000", "--"])
        .arg(env_file("PKL_LSP_JAVA"))
        .arg(format!("-Duser.home={}", tmp.display()))
        .arg("-jar")
        .arg(env_file("PKL_LSP_JAR"))
        .arg("--")
        .arg(file)
        .run_output()
        .unwrap_or_else(|error| panic!("spawn: {error}"))
}

#[test]
fn clean_file_has_no_diagnostics() {
    let out = run("clean.pkl");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(0i32),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(stdout.trim(), "");
}

#[test]
fn unused_local_is_reported_on_its_line() {
    let out = run("unused.pkl");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(1i32),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("\"line\":2"), "{stdout}");
}
