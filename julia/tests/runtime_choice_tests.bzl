"""Analysis tests for the Julia that a target resolves when no Linux host can run its actions."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/modules:versions.bzl", "JULIA_RUNTIME_VERSION")
load("//julia/private/runtime:defs.bzl", "julia_source_toolchain_targets", "julia_stock_toolchain_targets")

visibility("private")

_SOURCE = "runtime_choice_source"
_STOCK = "runtime_choice_stock"
_TOOLCHAIN_TYPES = {name: "//julia/tests:{}_toolchain_type".format(name) for name in [_SOURCE, _STOCK]}
_MACOS = str(Label("//tools/platforms:macos_arm64"))

RuntimeChoiceInfo = provider(
    doc = "The Julia toolchains that match a target.",
    fields = {"runtimes": "The names of the matching toolchains, whatever their registration order"},
)

def _fake_julia_impl(_ctx):
    return [platform_common.ToolchainInfo()]

_fake_julia = rule(implementation = _fake_julia_impl)

def _runtime_choice_impl(ctx):
    return [RuntimeChoiceInfo(runtimes = [name for name, kind in _TOOLCHAIN_TYPES.items() if ctx.toolchains[kind]])]

_runtime_choice = rule(
    implementation = _runtime_choice_impl,
    toolchains = [config_common.toolchain_type(kind, mandatory = False) for kind in _TOOLCHAIN_TYPES.values()],
)

def _choice_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.expected, analysistest.target_under_test(env)[RuntimeChoiceInfo].runtimes)
    return analysistest.end(env)

def _make(platform, toolchains):
    return analysistest.make(
        _choice_test_impl,
        attrs = {"expected": attr.string_list()},
        config_settings = {
            "//command_line_option:extra_execution_platforms": [_MACOS],
            "//command_line_option:extra_toolchains": [
                str(Label("//julia/tests:{}_{}_{}".format(_STOCK, JULIA_RUNTIME_VERSION, platform))),
                str(Label("//julia/tests:{}_{}".format(_SOURCE, platform))),
            ],
            "//command_line_option:host_platform": _MACOS,
            "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
            str(Label("//config:toolchains")): toolchains,
        },
    )

_linux_arm64_toolchains_on_test = _make("linux_arm64", True)
_linux_arm64_toolchains_off_test = _make("linux_arm64", False)
_linux_x86_64_toolchains_on_test = _make("linux_x86_64", True)
_linux_x86_64_toolchains_off_test = _make("linux_x86_64", False)
_windows_arm64_toolchains_on_test = _make("windows_arm64", True)
_windows_arm64_toolchains_off_test = _make("windows_arm64", False)
_windows_x86_64_toolchains_on_test = _make("windows_x86_64", True)
_windows_x86_64_toolchains_off_test = _make("windows_x86_64", False)

_TESTS = {
    "linux_arm64": (_linux_arm64_toolchains_on_test, _linux_arm64_toolchains_off_test),
    "linux_x86_64": (_linux_x86_64_toolchains_on_test, _linux_x86_64_toolchains_off_test),
    "windows_arm64": (_windows_arm64_toolchains_on_test, _windows_arm64_toolchains_off_test),
    "windows_x86_64": (_windows_x86_64_toolchains_on_test, _windows_x86_64_toolchains_off_test),
}

def julia_runtime_choice_tests(name, downloaded):
    """Asserts a macOS host building for another platform gets the source-built Julia, or no toolchain for a platform missing from downloaded, and the release only with the dx toolchains off."""
    for target, kind in _TOOLCHAIN_TYPES.items():
        native.toolchain_type(name = Label(kind).name)
        _fake_julia(name = target + "_julia")
    julia_source_toolchain_targets(
        name = _SOURCE,
        toolchain = ":{}_julia".format(_SOURCE),
        toolchain_type = _TOOLCHAIN_TYPES[_SOURCE],
    )
    julia_stock_toolchain_targets(
        name = _STOCK,
        toolchain = ":{}_julia".format(_STOCK),
        toolchain_type = _TOOLCHAIN_TYPES[_STOCK],
    )
    choice = name + "_choice"
    _runtime_choice(name = choice, tags = ["manual"])
    tests = []
    for platform, (toolchains_on_test, toolchains_off_test) in _TESTS.items():
        prefix = "{}_{}".format(name, platform)
        toolchains_on_test(
            name = prefix + "_toolchains_on",
            size = "small",
            expected = [_SOURCE] if platform in downloaded else [],
            target_under_test = ":" + choice,
        )
        toolchains_off_test(
            name = prefix + "_toolchains_off",
            size = "small",
            expected = [_STOCK],
            target_under_test = ":" + choice,
        )
        tests.extend([":" + prefix + "_toolchains_off", ":" + prefix + "_toolchains_on"])
    native.test_suite(
        name = name,
        tests = tests,
    )
