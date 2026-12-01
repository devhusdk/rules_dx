#[test]
fn one_macro_call_builds_each_compatible_app_with_no_flag() {
    let case = dx_nested_fixtures::stage("apple");
    case.use_lock("apple");
    let mut args = vec![
        "build",
        "--color=no",
        "--curses=no",
        "//phone:phone_app",
        "//share",
    ];
    if cfg!(target_arch = "aarch64") {
        args.push("//desk:desk_app");
    }
    let built = case.bazel(&args);
    if !built.status.success() {
        let xcodes = case.bazel(&[
            "query",
            "--output=build",
            "@bazel_tools//tools/cpp:host_xcodes",
        ]);
        panic!(
            "{}\nlocal_config_xcode:\n{}",
            built.combined(),
            xcodes.combined()
        );
    }
}
