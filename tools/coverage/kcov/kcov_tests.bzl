"""Analysis tests that a native test runs under kcov or sancov on the platforms it names, and nowhere else."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:coverage_tools.bzl", "coverage_tool_attrs", "coverage_tools_initializer")
load("//core:platform_analysistest.bzl", "platform_analysistest", "platform_target_test")
load(":kcov.bzl", "dx_kcov_attrs", "dx_kcov_test_coverage", "dx_kcov_tools")

visibility(["//fortran/tests/fixtures/calc", "//zig/tests", "//zig/tests/fixtures/calc", "//zig/tests/fixtures/module_tests"])

def _kcov_env_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    run_env = target[RunEnvironmentInfo].environment if RunEnvironmentInfo in target else {}
    if ctx.attr.kcov:
        upstream = run_env.get("DX_KCOV_UPSTREAM", "")
        asserts.true(env, upstream.endswith("/" + ctx.attr.upstream_name), "upstream is " + upstream)
        asserts.true(env, run_env.get("DX_KCOV_SOURCES", "").endswith(".kcov_sources"), "no kcov sources manifest")
        to_lcov = run_env.get("DX_TO_LCOV", "")
        asserts.true(env, to_lcov.endswith("/cli/runtime/dx_runtime"), "to_lcov is " + to_lcov)
        instrumented = [f.short_path for f in target[InstrumentedFilesInfo].instrumented_files.to_list()]
        asserts.equals(env, ctx.attr.instrumented, instrumented)
    else:
        asserts.false(env, "DX_KCOV_UPSTREAM" in run_env, "kcov env set: " + str(run_env))
    sancov = run_env.get("DX_SANCOV_UPSTREAM", "")
    if ctx.attr.sancov:
        asserts.true(env, sancov.endswith("/" + ctx.attr.upstream_name), "sancov upstream is " + sancov)
        asserts.equals(env, "sancov", run_env.get("DX_RUNTIME_TOOL", ""))
        runfiles = [f.short_path for f in target[DefaultInfo].default_runfiles.files.to_list()]
        asserts.true(
            env,
            [p for p in runfiles if p.removesuffix(".exe").endswith("cli/runtime/dx_runtime")] != [],
            "no dx_runtime in runfiles",
        )
    else:
        asserts.equals(env, "", sancov)
        asserts.false(env, "DX_RUNTIME_TOOL" in run_env, "DX_RUNTIME_TOOL set: " + str(run_env))
    return analysistest.end(env)

_ATTRS = {
    "instrumented": attr.string_list(),
    "kcov": attr.bool(),
    "sancov": attr.bool(),
    "upstream_name": attr.string(),
}

_COVERAGE = {
    "//command_line_option:collect_code_coverage": True,
    "//command_line_option:instrument_test_targets": False,
    "//command_line_option:instrumentation_filter": "^//",
}

def _platform_test(platform):
    return platform_analysistest(
        _kcov_env_impl,
        attrs = _ATTRS,
        config_settings = _COVERAGE | {"//command_line_option:platforms": str(Label(platform))},
    )

_linux_test = _platform_test("//tools/platforms:linux_x86_64")
_zig_macos_test = _platform_test("//tools/platforms:macos_arm64")
_zig_windows_test = _platform_test("//tools/platforms:windows_x86_64")

_PLATFORM_TESTS = {
    "//tools/platforms:linux_x86_64": _linux_test,
    "//tools/platforms:macos_arm64": _zig_macos_test,
    "//tools/platforms:windows_x86_64": _zig_windows_test,
}

_off_test = platform_analysistest(
    _kcov_env_impl,
    attrs = _ATTRS,
    config_settings = {"//command_line_option:collect_code_coverage": False},
)

def _platform_rule(platform):
    if platform not in _PLATFORM_TESTS:
        fail("dx_kcov_env_test has no analysis rule for {}; add it to kcov_tests.bzl".format(platform))
    return _PLATFORM_TESTS[platform]

def dx_kcov_env_test(name, target, upstream, instrumented, linux_platform, other_platforms = [], sancov_platforms = [], linux_host = []):
    """Asserts kcov runs on linux_platform, sancov on sancov_platforms, and neither elsewhere."""
    _platform_rule(linux_platform)(name = name, size = "small", target_under_test = target, kcov = True, upstream_name = upstream, instrumented = instrumented, target_compatible_with = linux_host)
    for platform in other_platforms:
        _platform_rule(platform)(name = name + "_kcov_" + Label(platform).name, size = "small", target_under_test = target, kcov = False, sancov = platform in sancov_platforms, upstream_name = upstream)
    _off_test(name = name + "_off", size = "small", target_under_test = target, kcov = False)

def dx_sancov_env_test(name, target, upstream, platform, **kwargs):
    """Asserts the test runs under sancov on platform."""
    _platform_rule(platform)(name = name, target_under_test = target, sancov = True, upstream_name = upstream, **kwargs)

def _no_kcov_probe_impl(ctx):
    coverage = dx_kcov_test_coverage(ctx, ctx.attr.upstream, [])
    return [coverage.env] if coverage else []

_no_kcov_probe = rule(
    implementation = _no_kcov_probe_impl,
    attrs = dx_kcov_attrs() | coverage_tool_attrs(dx_kcov_tools()) | {
        "upstream": attr.label(executable = True, cfg = "target"),
    },
    initializer = coverage_tools_initializer(dx_kcov_tools()),
)

def _no_kcov_env_impl(env, target):
    asserts.false(env, RunEnvironmentInfo in target, "kcov env set: " + str(target[RunEnvironmentInfo].environment if RunEnvironmentInfo in target else {}))

_unpinned_linux_test = platform_target_test(
    _no_kcov_env_impl,
    config_settings = _COVERAGE | {"//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64"))},
)

def dx_kcov_unpinned_test(name, upstream, size = "small"):
    """Asserts a Linux test whose kcov has no executable runs without kcov."""
    _no_kcov_probe(name = name + "_probe", dx_kcov = Label("//tools/coverage/kcov:none"), upstream = upstream, testonly = True)
    _unpinned_linux_test(name = name, size = size, target_under_test = name + "_probe")
