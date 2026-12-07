"""Analysis tests for the link flags and platform support of rust_fuzz_test."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")

_SUBSYSTEM = "-Clink-arg=/SUBSYSTEM:CONSOLE"

def _rustc_args(env):
    return [
        arg
        for action in analysistest.target_actions(env)
        if action.mnemonic == "Rustc"
        for arg in action.argv
    ]

def _subsystem_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.true(env, _SUBSYSTEM in _rustc_args(env), "want " + _SUBSYSTEM + " on the fuzz binary")
    return analysistest.end(env)

def _platform(name):
    return {"//command_line_option:platforms": str(Label("//tools/platforms:" + name))}

_windows_subsystem_test = platform_analysistest(_subsystem_impl, config_settings = _platform("windows_x86_64"))

SupportInfo = provider(doc = "Whether the fuzz sanitizer runtime is available.", fields = ["available"])

def _support_probe_impl(ctx):
    return [SupportInfo(available = ctx.attr.available)]

_support_probe = rule(
    implementation = _support_probe_impl,
    attrs = {"available": attr.bool()},
)

def _available_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.true(env, analysistest.target_under_test(env)[SupportInfo].available)
    return analysistest.end(env)

def _unavailable_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.false(env, analysistest.target_under_test(env)[SupportInfo].available)
    return analysistest.end(env)

_windows_x86_64_test = platform_analysistest(_available_impl, config_settings = _platform("windows_x86_64"))
_windows_arm64_test = platform_analysistest(_unavailable_impl, config_settings = _platform("windows_arm64"))

def fuzz_link_tests(name, fuzz_target):
    """Checks rust_fuzz_test links as a console program on Windows x86_64 and that Windows arm64 has no fuzz sanitizer runtime."""
    probe = name + "_probe"
    _support_probe(
        name = probe,
        available = select({
            Label("//core/platforms:fuzz_sanitizer_runtime"): True,
            "//conditions:default": False,
        }),
        tags = ["manual"],
    )
    _windows_subsystem_test(name = name + "_windows_subsystem", target_under_test = fuzz_target)
    _windows_x86_64_test(name = name + "_windows_x86_64", target_under_test = ":" + probe)
    _windows_arm64_test(name = name + "_windows_arm64", target_under_test = ":" + probe)
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_windows_subsystem",
            ":" + name + "_windows_x86_64",
            ":" + name + "_windows_arm64",
        ],
    )
