"""A quality tool whose runtime DLL sits in another directory than its binary, as a Windows toolchain's libraries do."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:test_configs.bzl", "TEST_CONFIGS")
load(":all_languages.bzl", "real_python_lint_aspect")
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
    env = analysistest.begin(ctx)
    requests = quality_requests(analysistest.target_under_test(env).actions)
    asserts.true(env, len(requests) > 0, "no action on the target carries a request")
    for request in requests:
        ruff = request.doc["tools"]["ruff"]
        dirs = [config_free(line) for name in ruff.get("dll_lists", []) for line in request.lists[name] if line]
        asserts.equals(env, 1, len(dirs), "ruff names one DLL directory: %s" % dirs)
        asserts.true(env, len(dirs) == 1 and dirs[0].endswith("/core/quality/testdata/dll_ruff_bin/lib"), "ruff names the DLL directory: %s" % dirs)
    return analysistest.end(env)

dll_dirs_test = analysistest.make(
    _dll_dirs_impl,
    extra_target_under_test_aspects = [real_python_lint_aspect],
    config_settings = dict(
        {str(Label(flag)): value for flag, value in TEST_CONFIGS["default"].items()},
        **{str(Label("//config:tool_ruff")): str(Label("//core/quality/testdata:dll_ruff"))},
    ),
)
