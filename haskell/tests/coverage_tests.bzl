"""Analysis tests for hpc LCOV coverage on Haskell test forwarders."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "strip_exe")

def _descriptor(env):
    for action in analysistest.target_actions(env):
        for output in action.outputs.to_list():
            if output.basename.endswith(".launch"):
                return action.content
    return None

def _coverage_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    descriptor = _descriptor(env)
    exe = target[DefaultInfo].files_to_run.executable
    if ctx.attr.expect_lcov:
        asserts.true(env, descriptor != None, "no coverage descriptor written")
        asserts.equals(env, target.label.name, strip_exe(exe.basename))
        lines = (descriptor or "").splitlines()
        asserts.true(env, len(lines) >= 6, descriptor)
        asserts.true(env, lines[0].startswith("program=") and strip_exe(lines[0]).endswith("cli/runtime/dx_runtime"), descriptor)
        asserts.equals(env, "env=DX_RUNTIME_TOOL\thpc_coverage", lines[1], descriptor)
        asserts.true(env, lines[2].startswith("path=") and "greeter_test_upstream" in lines[2] and not lines[2].endswith(".sh"), descriptor)
        asserts.true(env, lines[3].startswith("path=") and strip_exe(lines[3]).endswith("haskell/private/coverage/hpc_lcov_source"), descriptor)
        asserts.true(env, all([line.startswith("path=") and line.endswith(".mix") for line in lines[4:-1]]), descriptor)
        asserts.equals(env, "arg=--", lines[-1], descriptor)
        runfiles = [strip_exe(f.short_path) for f in target[DefaultInfo].default_runfiles.files.to_list()]
        asserts.true(env, "haskell/private/coverage/hpc_lcov_source" in runfiles, str(runfiles))
        asserts.true(env, "cli/runtime/dx_runtime" in runfiles, str(runfiles))
        asserts.true(env, target.label.package + "/" + target.label.name + ".launch" in runfiles, str(runfiles))
    else:
        asserts.equals(env, None, descriptor)
    return analysistest.end(env)

_coverage_on_test = analysistest.make(
    _coverage_impl,
    attrs = {"expect_lcov": attr.bool(default = True)},
    config_settings = {"//command_line_option:collect_code_coverage": True},
)

_coverage_off_test = analysistest.make(
    _coverage_impl,
    attrs = {"expect_lcov": attr.bool(default = False)},
)

def dx_haskell_coverage_tests(name, target, size):
    """Asserts a Haskell test converts hpc data to LCOV only under coverage."""
    _coverage_on_test(name = name + "_on", size = size, target_under_test = target)
    _coverage_off_test(name = name + "_off", size = size, tags = ["no-coverage"], target_under_test = target)
    native.test_suite(name = name, tests = [name + "_on", name + "_off"])
