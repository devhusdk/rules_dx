"""Analysis tests for the Julia that a Linux target resolves when no Linux host can run its actions."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

_JULIA_TOOLCHAIN = "@rules_julia//julia:toolchain_type"
_MACOS = str(Label("//tools/platforms:macos_arm64"))

RuntimeChoiceInfo = provider(
    doc = "The Julia toolchain a target resolves.",
    fields = {"runtime": "source, stock or none"},
)

def _runtime_choice_impl(ctx):
    toolchain = ctx.toolchains[_JULIA_TOOLCHAIN]
    if not toolchain:
        return [RuntimeChoiceInfo(runtime = "none")]
    return [RuntimeChoiceInfo(runtime = "source" if "/source_julia/" in toolchain.julia.path else "stock")]

_runtime_choice = rule(
    implementation = _runtime_choice_impl,
    toolchains = [config_common.toolchain_type(_JULIA_TOOLCHAIN, mandatory = False)],
)

def _choice_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.expected, analysistest.target_under_test(env)[RuntimeChoiceInfo].runtime)
    return analysistest.end(env)

def _make(platform, toolchains):
    return analysistest.make(
        _choice_test_impl,
        attrs = {"expected": attr.string(mandatory = True)},
        config_settings = {
            "//command_line_option:extra_execution_platforms": [_MACOS],
            "//command_line_option:host_platform": _MACOS,
            "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
            str(Label("//config:toolchains")): toolchains,
        },
    )

_linux_arm64_toolchains_on_test = _make("linux_arm64", True)
_linux_arm64_toolchains_off_test = _make("linux_arm64", False)
_linux_x86_64_toolchains_on_test = _make("linux_x86_64", True)
_linux_x86_64_toolchains_off_test = _make("linux_x86_64", False)

_TESTS = {
    "linux_arm64": (_linux_arm64_toolchains_on_test, _linux_arm64_toolchains_off_test),
    "linux_x86_64": (_linux_x86_64_toolchains_on_test, _linux_x86_64_toolchains_off_test),
}

def julia_runtime_choice_tests(name, downloaded):
    """Asserts a macOS host building for a Linux platform gets the source-built Julia, or no toolchain for a platform missing from downloaded, and the release only with the dx toolchains off."""
    choice = name + "_choice"
    _runtime_choice(name = choice, tags = ["manual"])
    tests = []
    for platform, (toolchains_on_test, toolchains_off_test) in _TESTS.items():
        prefix = "{}_{}".format(name, platform)
        toolchains_on_test(
            name = prefix + "_toolchains_on",
            size = "small",
            expected = "source" if platform in downloaded else "none",
            target_under_test = ":" + choice,
        )
        toolchains_off_test(
            name = prefix + "_toolchains_off",
            size = "small",
            expected = "stock",
            target_under_test = ":" + choice,
        )
        tests.extend([":" + prefix + "_toolchains_off", ":" + prefix + "_toolchains_on"])
    native.test_suite(
        name = name,
        tests = tests,
    )
