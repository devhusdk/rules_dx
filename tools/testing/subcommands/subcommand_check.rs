use dx_testing::{CommandExt as _, assert_exit_code, env_file, env_text};
use std::iter;
use std::process::{Command, Output};

fn run<'arg>(args: impl IntoIterator<Item = &'arg str>) -> (Output, String) {
    let dir = dx_test_scratch::tempdir("subcommand");
    let output = Command::new(env_file("DX_SUBCOMMAND_BINARY"))
        .args(args)
        .current_dir(dir.path())
        .env_remove("COVERAGE_DIR")
        .run_output()
        .unwrap_or_else(|error| panic!("run the binary: {error}"));
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (output, stderr)
}

fn another_subcommand_is_a_usage_error(subcommand: &str) {
    let (output, stderr) = run(["other"]);
    assert_exit_code(&output, 2);
    assert_eq!(
        stderr.trim_end(),
        format!("{subcommand}: the first argument must be {subcommand}")
    );
}

fn the_tool_gets_the_arguments_and_rejects_them(subcommand: &str) {
    let args = env_text("DX_SUBCOMMAND_ARGS");
    let wanted = env_text("DX_SUBCOMMAND_STDERR");
    let (output, stderr) = run(iter::once(subcommand).chain(args.lines()));
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains(&wanted), "{stderr}");
}

fn main() {
    let subcommand = env_text("DX_SUBCOMMAND");
    another_subcommand_is_a_usage_error(&subcommand);
    the_tool_gets_the_arguments_and_rejects_them(&subcommand);
}
