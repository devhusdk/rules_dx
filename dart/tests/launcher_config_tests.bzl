"""Analysis tests that the Dart forwarders link the upstream launcher configuration beside their executable and that a test under coverage carries the VM service."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//core/testing:defs.bzl", "coverage_subject_settings")
load("//dart/private:defs.bzl", "DART_COMPATIBLE_WITH")

visibility(["//dart/tests/fixtures/runtime"])

def _launcher_config_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    want = "{}/{}.launcher.json".format(target.label.package, target.label.name)
    found = [f.short_path for f in target[DefaultInfo].default_runfiles.files.to_list() if f.short_path == want]
    asserts.equals(env, 1 if ctx.attr.expect_config else 0, len(found), "{} in the runfiles of {}".format(want, target.label))
    return analysistest.end(env)

_launcher_config_test = analysistest.make(
    _launcher_config_test_impl,
    attrs = {"expect_config": attr.bool()},
)

def _vm_service_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    snapshots = [f.path for f in target[DefaultInfo].default_runfiles.files.to_list() if f.basename == "dart_runtime_service_vm.dart.snapshot"]

    # Why: the Dart SDK for Windows arm64 has no such snapshot, so its VM runs the built-in service.
    built_in = [action for action in analysistest.target_actions(env) if "--disable-experimental-vm-service" in (action.content or "")]
    asserts.equals(env, 1, len(snapshots) + len(built_in), "ways to start the VM service of {}".format(target.label))
    return analysistest.end(env)

vm_service_test = platform_analysistest(
    _vm_service_test_impl,
    config_settings = coverage_subject_settings() | {"//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64"))},
)

def launcher_config_tests(name):
    """Checks a launched binary and a test carry `<name>.launcher.json`, and an `exe` binary none."""
    cases = {
        "exe_binary": ("//dart/tests/fixtures/runtime:greet_bin", False),
        "kernel_binary": ("//dart/private/tools/dart_apitool:dart_apitool", True),
        "test": ("//dart/tests/fixtures/runtime:greet_test", True),
    }
    tests = []
    for case, (target, expect_config) in cases.items():
        _launcher_config_test(
            name = "{}_{}".format(name, case),
            size = "small",
            target_under_test = target,
            expect_config = expect_config,
            target_compatible_with = DART_COMPATIBLE_WITH,
        )
        tests.append(":{}_{}".format(name, case))
    native.test_suite(name = name, tests = tests)
