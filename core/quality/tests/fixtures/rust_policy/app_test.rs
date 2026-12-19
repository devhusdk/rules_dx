use std::process::Command;

use dx_testing::CommandExt as _;

#[test]
fn app_runs_silently() {
    let output = Command::new(dx_testing::env_file("APP"))
        .run_output()
        .expect("run app");
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
}
