"""A quality tool whose runtime DLL sits in another directory than its binary, as a Windows toolchain's libraries do."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:test_configs.bzl", "TEST_CONFIGS")
load(":all_languages.bzl", "real_pkl_format_aspect", "real_python_lint_aspect")
load(":request_args.bzl", "config_free", "quality_requests")

visibility("private")

def _dll_tool_impl(ctx):
    binary = ctx.actions.declare_file(ctx.label.name + "/bin/tool.exe")
    library = ctx.actions.declare_file(ctx.label.name + "/lib/runtime.dll")
    ctx.actions.write(binary, "stub\n", is_executable = True)
    ctx.actions.write(library, "stub\n")
    return [DefaultInfo(files = depset([binary]), runfiles = ctx.runfiles(files = [library]))]

dll_tool = rule(
    doc = "Writes a tool binary and a runtime DLL in another directory of its runfiles.",
    implementation = _dll_tool_impl,
)

def _dll_dirs_impl(ctx):
    """Checks the exec action stages the tool's DLL and the request names its directory."""
    env = analysistest.begin(ctx)
    actions = analysistest.target_under_test(env).actions
    requests = quality_requests(actions)
    asserts.true(env, len(requests) > 0, "no action on the target carries a request")
    for request in requests:
        tool = request.doc["tools"][ctx.attr.tool]
        dirs = [config_free(line) for name in tool.get("dll_lists", []) for line in request.lists[name] if line]
        asserts.equals(env, 1, len(dirs), "%s names one DLL directory: %s" % (ctx.attr.tool, dirs))
        asserts.true(env, len(dirs) == 1 and dirs[0].endswith("/core/quality/testdata/dll_tool_bin/lib"), "%s names the DLL directory: %s" % (ctx.attr.tool, dirs))
    execs = [a for a in actions if a.mnemonic.startswith("DxRealQuality")]
    asserts.true(env, len(execs) > 0, "no exec action on the target")
    for action in execs:
        asserts.true(env, "runtime.dll" in [f.basename for f in action.inputs.to_list()], "%s does not stage the DLL of %s" % (action.mnemonic, ctx.attr.tool))
    return analysistest.end(env)

def _dll_dirs_test(aspect, tool, config):
    return analysistest.make(
        _dll_dirs_impl,
        attrs = {"tool": attr.string(default = tool)},
        extra_target_under_test_aspects = [aspect],
        config_settings = dict(
            {str(Label(flag)): value for flag, value in TEST_CONFIGS[config].items()},
            **{str(Label("//config:tool_" + tool)): str(Label("//core/quality/testdata:dll_quality_tool"))},
        ),
    )

dll_dirs_test = _dll_dirs_test(real_python_lint_aspect, "ruff", "default")

dll_dirs_fallback_test = _dll_dirs_test(real_pkl_format_aspect, "pkl", "shared")
