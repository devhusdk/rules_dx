"""Tests of the native launcher of a js_binary, the one it always has on Windows, and of the one built from our patched source."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_nodejs//nodejs:toolchain.bzl", "nodejs_toolchain")
load("//core:platform_analysistest.bzl", "platform_target_test")

visibility("private")

_HERMETIC = "@aspect_rules_js//js:use_hermetic_launcher"
_EXTRA_TOOLCHAINS = "//command_line_option:extra_toolchains"
_LAUNCHER_KINDS = ["finalizer", "template"]

def _hermetic_transition_impl(settings, attr):
    launchers = [str(Label("//javascript/tests:source_launcher_%s" % kind)) for kind in _LAUNCHER_KINDS] if attr.from_source else []
    return {
        _EXTRA_TOOLCHAINS: settings[_EXTRA_TOOLCHAINS] + launchers,
        _HERMETIC: True,
    }

_hermetic_transition = transition(
    implementation = _hermetic_transition_impl,
    inputs = [_EXTRA_TOOLCHAINS],
    outputs = [_EXTRA_TOOLCHAINS, _HERMETIC],
)

def _native_js_binary_impl(ctx):
    info = ctx.attr.binary[0][DefaultInfo]
    executable = info.files_to_run.executable
    return [DefaultInfo(
        files = depset([executable]),
        runfiles = ctx.runfiles(files = [executable]).merge(info.default_runfiles),
    )]

native_js_binary = rule(
    doc = "Exposes a js_binary with its native launcher, on every host.",
    implementation = _native_js_binary_impl,
    attrs = {
        "binary": attr.label(cfg = _hermetic_transition, doc = "The js_binary.", executable = True, mandatory = True),
        "from_source": attr.bool(doc = "Whether to take the launcher built from our patched source instead of the one users get on the host."),
    },
)

def source_launcher_toolchains(name):
    """Declares the toolchains of the launchers built from source, <name>_<kind>, which native_js_binary selects with from_source."""
    for kind in _LAUNCHER_KINDS:
        native.toolchain(
            name = "%s_%s" % (name, kind),
            toolchain = "//python/private/toolchain/venv_launcher:stub",
            toolchain_type = "@hermetic_launcher//launcher:%s_toolchain_type" % kind,
        )

def _windows_launcher_impl(env, target):
    info = target[DefaultInfo]
    executable = info.files_to_run.executable
    asserts.equals(env, "exe", executable.extension)
    scripts = [f.basename for f in info.files.to_list() + info.default_runfiles.files.to_list() if f.dirname == executable.dirname and f.extension in ["bat", "cmd", "sh"]]
    asserts.equals(env, [], scripts, "the launcher needs a shell")

_windows_launcher_test = platform_target_test(
    _windows_launcher_impl,
    config_settings = {
        "//command_line_option:extra_toolchains": [str(Label("//javascript/tests:windows_stub_node_toolchain"))],
        "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64")),
    },
)

def windows_launcher_tests(name, targets):
    """Declares a stub Windows node, and one test per case name of targets that its js_binary is a native program there."""
    write_file(name = "windows_stub_exe", out = "windows_stub.exe", content = [""], is_executable = True, testonly = False)
    nodejs_toolchain(name = "windows_stub_node", node = ":windows_stub_exe", testonly = False)
    native.toolchain(
        name = "windows_stub_node_toolchain",
        target_compatible_with = ["@platforms//os:windows"],
        toolchain = ":windows_stub_node",
        toolchain_type = "@rules_nodejs//nodejs:runtime_toolchain_type",
    )
    for case, target in targets.items():
        _windows_launcher_test(name = "{}_{}".format(name, case), size = "small", target_under_test = target)
    native.test_suite(name = name, tests = ["{}_{}".format(name, case) for case in targets])
