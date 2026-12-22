"""Analysis tests for the Windows tsc launcher."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_nodejs//nodejs:toolchain.bzl", "nodejs_toolchain")
load("@rules_shell//shell/toolchains:sh_toolchain.bzl", "sh_toolchain")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//core:rlocation.bzl", "rlocation_path")
load("//tools/testing:analysis_actions.bzl", "batch_refused_arguments")

visibility(["//astro/tests/fixtures/app_config", "//svelte/tests/fixtures/app", "//typescript/tests/fixtures/hello"])

def _bin_relative(ctx, file):
    return file.path[len(ctx.bin_dir.path) + 1:]

def _windows_launcher_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    launcher = target[DefaultInfo].files_to_run.executable
    tool = ctx.executable.tool
    writes = [a for a in analysistest.target_actions(env) if a.mnemonic == "FileWrite" and launcher in a.outputs.to_list()]
    asserts.equals(env, 1, len(writes))
    content = writes[0].content
    for line in [
        "if defined RUNFILES_MANIFEST_FILE if exist \"%RUNFILES_MANIFEST_FILE%\" goto run\r\n",
        "set \"RUNFILES_MANIFEST_FILE=%~f0.runfiles_manifest\"\r\n",
        "if exist \"%~f0.runfiles\\MANIFEST\" set \"RUNFILES_MANIFEST_FILE=%~f0.runfiles\\MANIFEST\"\r\n",
        "if exist \"%RUNFILES_MANIFEST_FILE%\" goto run\r\nset \"RUNFILES_MANIFEST_FILE=\"\r\nif exist \"%~f0.runfiles\" set \"RUNFILES_DIR=%~f0.runfiles\"\r\n",
    ]:
        asserts.true(env, line in content, "missing line: " + line)
    asserts.equals(env, 1, content.count("set \"RUNFILES_DIR="), "RUNFILES_DIR is set only on the fallback that unsets RUNFILES_MANIFEST_FILE: " + content)
    rel = ("../" * _bin_relative(ctx, launcher).count("/") + _bin_relative(ctx, tool)).replace("/", "\\")
    runfile = rlocation_path(ctx, tool).replace("/", "\\")
    run = "".join([
        ":run\r\n",
        "if not exist \"%~dp0" + rel + "\" goto runfiles\r\n",
        "\"%~dp0" + rel + "\" %*\r\n",
        "exit /b %errorlevel%\r\n",
        ":runfiles\r\n",
        "\"%~f0.runfiles\\" + runfile + "\" %*\r\n",
    ])
    asserts.true(env, content.endswith(run), "expected %r at the end of %r" % (run, content))
    asserts.false(env, "call " in content, "call re-expands % and doubles ^ in arguments: " + content)
    asserts.true(env, tool in target[DefaultInfo].default_runfiles.files.to_list(), "launcher runfiles lack " + tool.path)
    asserts.true(env, hasattr(target[OutputGroupInfo], "execroot_data_files"), "launcher lacks the execroot_data_files output group")
    return analysistest.end(env)

windows_launcher_test = platform_analysistest(
    _windows_launcher_impl,
    attrs = {"tool": attr.label(default = "//javascript/private/quality/typescript:tsc", executable = True, cfg = "target")},
)

_STUB_TOOLCHAINS = [
    str(Label("@bazel_tools//tools/launcher:3_no_launcher_toolchain")),
    str(Label("//typescript/tests:windows_select_stub_node_toolchain")),
    str(Label("//typescript/tests:windows_select_stub_sh_toolchain")),
]

def windows_select_stub_toolchains(name):
    """Declares the stub Windows node and sh toolchains that the select tests resolve when name is windows_select_stub in //typescript/tests."""
    write_file(name = name + "_exe", out = name + ".exe", content = [""], is_executable = True, testonly = False)
    nodejs_toolchain(name = name + "_node", node = ":" + name + "_exe", npm = ":" + name + "_exe", testonly = False)
    sh_toolchain(name = name + "_sh", path = "C:/msys64/usr/bin/bash.exe", testonly = False)
    for kind, toolchain_type in [("node", "@rules_nodejs//nodejs:runtime_toolchain_type"), ("sh", "@rules_shell//shell:toolchain_type")]:
        native.toolchain(
            name = "{}_{}_toolchain".format(name, kind),
            target_compatible_with = ["@platforms//os:windows"],
            toolchain = ":{}_{}".format(name, kind),
            toolchain_type = toolchain_type,
        )

def _windows_select_impl(ctx):
    env = analysistest.begin(ctx)
    executable = analysistest.target_under_test(env)[DefaultInfo].files_to_run.executable
    asserts.equals(env, ctx.attr.basename, executable.basename)
    return analysistest.end(env)

windows_select_test = platform_analysistest(
    _windows_select_impl,
    attrs = {"basename": attr.string(mandatory = True)},
    config_settings = {
        "//command_line_option:extra_toolchains": _STUB_TOOLCHAINS,
        "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64")),
    },
)

def _default_select_impl(ctx):
    env = analysistest.begin(ctx)
    executable = analysistest.target_under_test(env)[DefaultInfo].files_to_run.executable
    asserts.equals(env, ctx.attr.tool.label, executable.owner)
    return analysistest.end(env)

default_select_test = platform_analysistest(
    _default_select_impl,
    attrs = {"tool": attr.label(default = "//javascript/private/quality/typescript:tsc", executable = True, cfg = "target")},
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64"))},
)

_CASES = [
    ("tsc", "//typescript/private:tsc", "//javascript/private/quality/typescript:tsc"),
    ("svelte_tsc", "//javascript/private/quality/bin:svelte_tsc_tool", "//javascript/private/quality/bin:svelte_tsc"),
    ("protoc_gen_es", "//javascript/private/quality/bin:protoc_gen_es_tool", "//javascript/private/quality/bin:protoc_gen_es"),
    ("typedoc", "//javascript/private/quality/bin:typedoc_tool", "//javascript/private/quality/bin:typedoc"),
    ("svelte_component_meta", "//javascript/private/quality/bin:svelte_component_meta_tool", "//javascript/private/quality/bin:svelte_component_meta"),
]

def windows_tool_tests(name, size = "small"):
    """Declares the launcher and select tests for each js_build_tool case."""
    tests = []
    for case, alias, tool in _CASES:
        prefix = "{}_{}".format(name, case)
        windows_launcher_test(name = prefix + "_windows_launcher", target_under_test = alias + "_windows", tool = tool, size = size)
        windows_select_test(
            name = prefix + "_windows_select",
            target_under_test = alias,
            basename = Label(alias).name + "_windows.bat",
            size = size,
        )
        default_select_test(name = prefix + "_default_select", target_under_test = alias, tool = tool, size = size)
        tests += [prefix + "_windows_launcher", prefix + "_windows_select", prefix + "_default_select"]
    native.test_suite(name = name, tests = tests)

def _batch_arguments_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic.startswith("Ts")]
    mnemonics = [a.mnemonic for a in actions]
    asserts.true(env, "TsValidateOptions" in mnemonics, "no TsValidateOptions action in {}".format(mnemonics))
    for action in actions:
        asserts.equals(env, [], batch_refused_arguments(action), "{} runs a batch file on Windows".format(action.mnemonic))
    return analysistest.end(env)

_batch_arguments_test = analysistest.make(_batch_arguments_impl)

def ts_project_tool_tests(name, project):
    """Declares the launcher and select tests for the per-project tsc and validator tools, and a test of the arguments they get."""
    _batch_arguments_test(name = name + "_batch_arguments", target_under_test = ":" + project, size = "small")
    tests = [name + "_batch_arguments"]
    for tool in ["tsc", "validator"]:
        prefix = "{}_{}".format(name, tool)
        alias = ":{}_{}".format(project, tool)
        upstream = Label("//javascript/private/quality/typescript:" + tool)
        windows_launcher_test(name = prefix + "_windows_launcher", target_under_test = alias + "_windows", tool = upstream, size = "small")
        windows_select_test(
            name = prefix + "_windows_select",
            target_under_test = alias,
            basename = "{}_{}_windows.bat".format(project, tool),
            size = "small",
        )
        default_select_test(name = prefix + "_default_select", target_under_test = alias, tool = upstream, size = "small")
        tests += [prefix + "_windows_launcher", prefix + "_windows_select", prefix + "_default_select"]
    native.test_suite(name = name, tests = tests)

def framework_build_tool_tests(name, build, size = "small"):
    """Declares the launcher and select tests for the build tool of one framework build."""
    alias = ":{}_dx_tool_build".format(build)
    tool = ":{}_dx_tool".format(build)
    windows_launcher_test(name = name + "_windows_launcher", target_under_test = alias + "_windows", tool = tool, size = size)
    windows_select_test(
        name = name + "_windows_select",
        target_under_test = alias,
        basename = "{}_dx_tool_build_windows.bat".format(build),
        size = size,
    )
    default_select_test(name = name + "_default_select", target_under_test = alias, tool = tool, size = size)
    native.test_suite(name = name, tests = [name + "_windows_launcher", name + "_windows_select", name + "_default_select"])
