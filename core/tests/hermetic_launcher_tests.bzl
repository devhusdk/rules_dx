"""Analysis tests of the native launcher toolchains that Windows resolves."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")

visibility("private")

_TEMPLATE = "@hermetic_launcher//launcher:template_toolchain_type"
_FINALIZER = "@hermetic_launcher//launcher:finalizer_toolchain_type"
_VENV = "//python/private/toolchain:venv_launcher_toolchain_type"
_BUILT = "python/private/toolchain/venv_launcher/bin/"

_ProbeInfo = provider(doc = "Resolved launcher files by kind.", fields = ["files"])

def _stub_probe_impl(ctx):
    templates = ctx.toolchains[_TEMPLATE].templatetoolchaininfo
    return [_ProbeInfo(files = {
        "finalize-stub": ctx.toolchains[_FINALIZER].finalizer_info.finalizer,
        "runfiles-stub": templates.template_exe,
        "runfiles-stub-large": templates.large_template_exe,
    })]

_stub_probe = rule(implementation = _stub_probe_impl, toolchains = [_TEMPLATE, _FINALIZER])

def _venv_probe_impl(ctx):
    toolchain = ctx.toolchains[_VENV]
    return [_ProbeInfo(files = {
        "finalize-stub": toolchain.finalizer,
        "runfiles-stub-large": toolchain.template,
    })]

_venv_probe = rule(implementation = _venv_probe_impl, toolchains = [_VENV])

def _config(target, build_machine, toolchains):
    return {
        "//command_line_option:extra_execution_platforms": [str(build_machine)],
        "//command_line_option:platforms": [str(target)],
        str(Label("//config:toolchains")): toolchains,
    }

def _built(target_cpu, build_cpu):
    def impl(env, target):
        for kind, file in target[_ProbeInfo].files.items():
            cpu = build_cpu if kind == "finalize-stub" else target_cpu
            asserts.equals(env, "{}{}-{}-windows.exe".format(_BUILT, kind, cpu), file.short_path)

    return impl

def _released(env, target):
    for kind, file in target[_ProbeInfo].files.items():
        asserts.false(env, file.short_path.startswith(_BUILT), "%s comes from our build: %s" % (kind, file.short_path))

_ARM64 = Label("//tools/platforms:windows_arm64_no_msvc")
_X86_64 = Label("//tools/platforms:windows_x86_64_no_msvc")

_arm64_test = platform_target_test(
    _built("aarch64", "aarch64"),
    config_settings = _config(_ARM64, _ARM64, True),
)

_x86_64_test = platform_target_test(
    _built("x86_64", "x86_64"),
    config_settings = _config(_X86_64, _X86_64, True),
)

_arm64_on_x86_64_test = platform_target_test(
    _built("aarch64", "x86_64"),
    config_settings = _config(_ARM64, _X86_64, True),
)

_x86_64_on_arm64_test = platform_target_test(
    _built("x86_64", "aarch64"),
    config_settings = _config(_X86_64, _ARM64, True),
)

_toolchains_off_test = platform_target_test(
    _released,
    config_settings = _config(_X86_64, _X86_64, False),
)

_BUILT_TESTS = {
    "arm64": _arm64_test,
    "arm64_on_x86_64": _arm64_on_x86_64_test,
    "x86_64": _x86_64_test,
    "x86_64_on_arm64": _x86_64_on_arm64_test,
}

def hermetic_launcher_tests(name, size = "small"):
    """Instantiates the launcher toolchain analysis tests over target and build CPUs, and with the toolchains off."""
    tests = [name + "_toolchains_off_test"]
    _stub_probe(name = name + "_stub_subject")
    _venv_probe(name = name + "_venv_subject", tags = ["manual"])
    _toolchains_off_test(name = tests[0], size = size, target_under_test = ":" + name + "_stub_subject")
    for subject in ["stub", "venv"]:
        for case, test in _BUILT_TESTS.items():
            tests.append("_".join([name, subject, case, "test"]))
            test(name = tests[-1], size = size, target_under_test = ":{}_{}_subject".format(name, subject))
    native.test_suite(name = name, tests = tests)
