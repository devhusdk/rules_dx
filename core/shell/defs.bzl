"""shell_binary and shell_test: bash and sh scripts started by the native launcher."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:coverage_tools.bzl", "coverage_tool")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_tools", "dx_native_test_coverage")
load("//core:platform_key.bzl", "on_os", "on_windows")
load("//core:resources.bzl", "dx_without_resource_tags")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_data_coverage_aspect", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_upstream_tags", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:checked_source_libraries.bzl", "SHELL_CHECKS")
load("//core/quality:source_libraries.bzl", "shell_name_error", _shell_sources = "shell_library")

visibility(["//core/..."])

# Why: shell rules need a bash, which dx provides on Linux, macOS and Windows only.
_COMPATIBLE_WITH = on_os([Label("@platforms//:incompatible")], windows = [], macos = [], linux = [])

def _copied_scripts(ctx, script):
    """Returns the descriptor lines of the scripts that a test gets as files of its own instead of links into the checkout."""
    sourced = depset(transitive = [target[DefaultInfo].default_runfiles.files for target in ctx.attr.deps] + [target.files for target in ctx.attr.deps])
    return ["copy=" + rlocation_path(ctx, file) for file in [script] + sourced.to_list() if file.extension in ["sh", "bash", "bats", ""]]

def _interpreted(ctx, script):
    return struct(lines = ["script=" + rlocation_path(ctx, script)], files = [])

def _shell_impl(ctx, extra_lines = lambda ctx, script: [], plan = _interpreted):
    if len(ctx.files.srcs) != 1:
        fail("%s: srcs must hold the one script to run, got %d files; list the scripts it sources in deps" % (ctx.label, len(ctx.files.srcs)))
    script = ctx.files.srcs[0]
    error = shell_name_error(script.basename)
    if error:
        fail("%s: %s" % (ctx.label, error))
    planned = plan(ctx, script)
    lines = planned.lines
    if ctx.file.bash:
        bash = rlocation_path(ctx, ctx.file.bash)
        lines += ["program=" + bash, "path_dir=" + bash]
    lines += extra_lines(ctx, script)
    launcher, _, runfiles = write_native_launcher(ctx, "\n".join(lines) + "\n")
    needed = ctx.attr.data + ctx.attr.deps + ([ctx.attr.bash] if ctx.attr.bash else [])
    return [
        DefaultInfo(
            executable = launcher,
            files = depset([launcher]),
            runfiles = runfiles.merge_all(
                [ctx.runfiles(files = [script] + planned.files, transitive_files = depset(transitive = [target.files for target in needed]))] +
                [target[DefaultInfo].default_runfiles for target in needed],
            ),
        ),
        coverage_common.instrumented_files_info(ctx, dependency_attributes = ["data", "deps"]),
    ]

def _shell_test_impl(ctx):
    return _shell_impl(ctx, _copied_scripts)

def _bats(ctx, script):
    bats = ctx.toolchains[_BATS_TOOLCHAIN].batsinfo
    libraries = []
    for library in bats.libraries:
        link = ctx.actions.declare_directory("%s.bats_libraries/%s" % (ctx.label.name, library.basename))
        ctx.actions.symlink(output = link, target_file = library)
        libraries.append(link)
    lines = [
        "script=" + rlocation_path(ctx, bats.core) + "/bin/bats",
        "env_flag=--filter\tTESTBRIDGE_TEST_ONLY",
        "path=" + rlocation_path(ctx, script),
    ]
    if libraries:
        lines.append("env_shell_dir=BATS_LIB_PATH\t" + rlocation_path(ctx, libraries[0]))
    return struct(lines = lines, files = [bats.core] + libraries)

def _shell_bats_test_impl(ctx):
    return _shell_impl(ctx, _copied_scripts, _bats)

_BATS_TOOLCHAIN = "@bazel_lib//lib:bats_toolchain_type"

_ATTRS = NATIVE_LAUNCHER_ATTRS | {
    "bash": attr.label(allow_single_file = True, doc = "The bash that runs the script, with its programs beside it. Without one, the first line of the script names the shell of the machine."),
    "data": attr.label_list(allow_files = True, doc = "Files and programs the script uses at run time."),
    "deps": attr.label_list(providers = [DefaultInfo], doc = "The shell_library targets whose scripts this script sources."),
    "srcs": attr.label_list(allow_files = True, mandatory = True, doc = "The one script to run."),
}

_shell_binary = rule(
    implementation = _shell_impl,
    doc = "Runs one bash or sh script.",
    attrs = _ATTRS,
    executable = True,
)

_shell_test = rule(
    implementation = _shell_test_impl,
    doc = "Runs one bash or sh script as a test.",
    attrs = _ATTRS,
    test = True,
)

_shell_bats_test = rule(
    implementation = _shell_bats_test_impl,
    doc = "Runs the tests of one bats file.",
    attrs = _ATTRS,
    test = True,
    toolchains = [_BATS_TOOLCHAIN],
)

_SHELL = dx_language_spec(what = "shell_*", quality_specs = [("shell", ["sh", "bash", "bats", ""])], allow_files = True)

_shell_forward_binary = dx_executable_forward_rule(_SHELL, "executable", dx_forward_spec())

_shell_forward_test = dx_executable_forward_rule(
    _SHELL,
    "test",
    dx_forward_spec(
        extra_attrs = dx_lcov_merger_attr() | dx_native_coverage_attrs(),
        upstream_aspects = [dx_data_coverage_aspect],
        coverage_providers = dx_native_test_coverage,
        coverage_tools = dx_native_coverage_tools() | {
            "cc_toolchain": coverage_tool(Label("//core/shell:coverage_cc_toolchain"), executable = False),
        },
    ),
)

def _declare(wrap, upstream_rule, forward_rule, name, srcs, sources_tags, kwargs):
    """Declares a shell target whose checks read the sources only, so that they need neither its data nor the bash for Windows."""
    kwargs = dx_language_kwargs(kwargs, compatible_with = _COMPATIBLE_WITH)
    sources = name + "_sources"
    _shell_sources(
        name = sources,
        srcs = srcs,
        deps = kwargs.get("deps"),
        tags = dx_upstream_tags(sources_tags),
        testonly = kwargs.get("testonly"),
        visibility = ["//visibility:private"],
    )
    wrap(
        name = name,
        upstream_rule = upstream_rule,
        forward_rule = forward_rule,
        srcs = srcs,
        upstream_kwargs = kwargs | {"bash": on_windows(Label("//core/msys2:bash"), None)},
        checks = SHELL_CHECKS,
        checked_target = sources,
        **kwargs,
    )

def shell_binary(name, *, srcs, **kwargs):
    """Runs one bash or sh script, with the shell of the machine on Linux and macOS and the pinned bash on Windows."""
    _declare(dx_wrap_binary, _shell_binary, _shell_forward_binary, name, srcs, kwargs.get("tags"), kwargs)

def shell_test(name, *, srcs, **kwargs):
    """A test that passes when its bash or sh script exits with 0, or when every test of its .bats file passes. The script runs as that of shell_binary does."""
    upstream_rule = _shell_bats_test if str(srcs[0]).endswith(".bats") else _shell_test
    _declare(dx_wrap_test, upstream_rule, _shell_forward_test, name, srcs, dx_without_resource_tags(kwargs.get("tags")), kwargs)
