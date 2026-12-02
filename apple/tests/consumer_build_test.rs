#[test]
fn one_macro_call_builds_each_compatible_app_with_no_flag() {
    let case = dx_nested_fixtures::locked("apple");
    let built = case.bazel(&dx_nested_fixtures::apple_build());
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
