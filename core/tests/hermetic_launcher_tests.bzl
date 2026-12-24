"""Analysis test that Windows arm64 resolves the hermetic_launcher stub toolchains."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")

visibility("private")

_TEMPLATE = "@hermetic_launcher//launcher:template_toolchain_type"
_FINALIZER = "@hermetic_launcher//launcher:finalizer_toolchain_type"

_ProbeInfo = provider(doc = "Resolved launcher stub files.", fields = ["template", "finalizer"])

def _probe_impl(ctx):
    return [_ProbeInfo(
        template = ctx.toolchains[_TEMPLATE].templatetoolchaininfo.template_exe,
        finalizer = ctx.toolchains[_FINALIZER].finalizer_info.finalizer,
    )]

_probe = rule(implementation = _probe_impl, toolchains = [_TEMPLATE, _FINALIZER])

def _impl(env, target):
    info = target[_ProbeInfo]
    template = info.template.basename
    finalizer = info.finalizer.basename
    asserts.equals(env, "runfiles-stub-aarch64-windows.exe", template)
    asserts.equals(env, "finalize-stub-aarch64-windows.exe", finalizer)

_WINDOWS_ARM64 = [str(Label("//tools/platforms:windows_arm64_no_msvc"))]

_windows_arm64_test = platform_target_test(
    _impl,
    config_settings = {
        "//command_line_option:platforms": _WINDOWS_ARM64,
        "//command_line_option:extra_execution_platforms": _WINDOWS_ARM64,
    },
)

def hermetic_launcher_tests(name, size = "small"):
    """Instantiates the Windows arm64 launcher toolchain analysis test."""
    _probe(name = name + "_subject")
    _windows_arm64_test(name = name + "_test", size = size, target_under_test = ":" + name + "_subject")
    native.test_suite(name = name, tests = [":" + name + "_test"])
