"""Analysis tests of the hermetic_launcher toolchains that Windows resolves."""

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

def _check(cpu):
    def impl(env, target):
        info = target[_ProbeInfo]
        for kind, file in [("runfiles-stub", info.template), ("finalize-stub", info.finalizer)]:
            asserts.equals(env, "python/private/toolchain/venv_launcher/bin/{}-{}-windows.exe".format(kind, cpu), file.short_path)

    return impl

def _config(platform):
    platforms = [str(platform)]
    return {
        "//command_line_option:extra_execution_platforms": platforms,
        "//command_line_option:platforms": platforms,
    }

_windows_arm64_test = platform_target_test(
    _check("aarch64"),
    config_settings = _config(Label("//tools/platforms:windows_arm64_no_msvc")),
)

_windows_x86_64_test = platform_target_test(
    _check("x86_64"),
    config_settings = _config(Label("//tools/platforms:windows_x86_64_no_msvc")),
)

def hermetic_launcher_tests(name, size = "small"):
    """Instantiates the launcher toolchain analysis tests of both Windows CPUs."""
    _probe(name = name + "_subject")
    _windows_arm64_test(name = name + "_arm64_test", size = size, target_under_test = ":" + name + "_subject")
    _windows_x86_64_test(name = name + "_x86_64_test", size = size, target_under_test = ":" + name + "_subject")
    native.test_suite(name = name, tests = [name + "_arm64_test", name + "_x86_64_test"])
