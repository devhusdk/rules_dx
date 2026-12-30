"""Analysis tests that the bazel_lib Windows launchers run the sh toolchain's shell file, or its path when it has none."""

load("@aspect_bazel_lib//lib:windows_utils.bzl", aspect_create_launcher = "create_windows_native_launcher_script")
load("@bazel_lib//lib:windows_utils.bzl", "create_windows_native_launcher_script")
load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_shell//shell/toolchains:sh_toolchain.bzl", "sh_toolchain")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility("private")

_SH_TOOLCHAIN_TYPE = "@bazel_tools//tools/sh:toolchain_type"

_CREATORS = {
    "aspect_bazel_lib": aspect_create_launcher,
    "bazel_lib": create_windows_native_launcher_script,
}

def _probe_impl(ctx):
    launchers = []
    for lib, create in _CREATORS.items():
        script = ctx.actions.declare_file("{}_{}.sh".format(ctx.label.name, lib))
        ctx.actions.write(script, "", is_executable = True)
        launchers.append(create(ctx, script))
    return [DefaultInfo(files = depset(launchers))]

_probe = rule(implementation = _probe_impl, toolchains = [_SH_TOOLCHAIN_TYPE])

def _impl(ctx):
    env = analysistest.begin(ctx)
    contents = {}
    for action in analysistest.target_actions(env):
        for output in action.outputs.to_list():
            if output.extension == "bat":
                contents[output.basename] = action.content
    probe = analysistest.target_under_test(env).label.name
    for lib in _CREATORS:
        basename = "{}_{}.bat".format(probe, lib)
        content = contents.get(basename, "")
        asserts.true(env, ctx.attr.expected in content.splitlines(), "%s does not set bash_bin with %r:\n%s" % (basename, ctx.attr.expected, content))
        asserts.false(env, '"" -c' in content, basename + " runs an empty bash path")
    return analysistest.end(env)

_TOOLCHAINS = "sh_launcher"

def _make(kind):
    return platform_analysistest(
        _impl,
        attrs = {"expected": attr.string(mandatory = True)},
        config_settings = {
            "//command_line_option:extra_toolchains": [str(Label("//core/tests:{}_{}_toolchain".format(_TOOLCHAINS, kind)))],
            "//command_line_option:platforms": [str(Label("//tools/platforms:windows_x86_64_no_msvc"))],
        },
    )

_shell_test = _make("shell")
_path_test = _make("path")

def sh_launcher_tests(name):
    """Declares the shell file and path sh toolchains and the launcher analysis tests that use them."""
    write_file(name = _TOOLCHAINS + "_bash", out = _TOOLCHAINS + "_bash.exe", content = [""], is_executable = True)
    sh_toolchain(name = _TOOLCHAINS + "_shell", shell = ":" + _TOOLCHAINS + "_bash")
    sh_toolchain(name = _TOOLCHAINS + "_path", path = "C:/msys64/usr/bin/bash.exe")
    for kind in ["shell", "path"]:
        native.toolchain(
            name = "{}_{}_toolchain".format(_TOOLCHAINS, kind),
            # Why: the toolchain under test is a Windows toolchain.
            target_compatible_with = ["@platforms//os:windows"],
            toolchain = ":{}_{}".format(_TOOLCHAINS, kind),
            toolchain_type = "@rules_shell//shell:toolchain_type",
        )
    _probe(name = name + "_subject", tags = ["manual"])
    _shell_test(
        name = name + "_shell_test",
        expected = 'call :rlocation "_main/{}/{}_bash.exe" bash_bin'.format(native.package_name(), _TOOLCHAINS),
        size = "small",
        target_under_test = ":" + name + "_subject",
    )
    _path_test(
        name = name + "_path_test",
        expected = 'set "bash_bin=C:/msys64/usr/bin/bash.exe"',
        size = "small",
        target_under_test = ":" + name + "_subject",
    )
    native.test_suite(name = name, tests = [":" + name + "_shell_test", ":" + name + "_path_test"])
