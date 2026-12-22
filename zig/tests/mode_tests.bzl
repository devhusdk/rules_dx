"""Analysis tests for the Zig optimize mode the wrappers build in."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility(["//zig/tests/fixtures/bench", "//zig/tests/fixtures/hello"])

_ZIG_MODE = str(Label("//zig/private/toolchain:mode"))

_NO_COVERAGE = {"//command_line_option:collect_code_coverage": False}

_ZigArgvInfo = provider(doc = "Zig compile command lines under one wrapper.", fields = {"argvs": "list of argv lists"})

def _zig_argv_aspect_impl(target, ctx):
    """Collects the Zig compile argv of the target and the wrapped targets under it."""
    argvs = [list(a.argv) for a in target.actions if a.mnemonic.startswith("ZigBuild")]
    for attr in ("upstream", "actual"):
        dep = getattr(ctx.rule.attr, attr, None)
        if type(dep) == "list":
            dep = dep[0]
        if dep and _ZigArgvInfo in dep:
            argvs.extend(dep[_ZigArgvInfo].argvs)
    return [_ZigArgvInfo(argvs = argvs)]

_zig_argv_aspect = aspect(
    implementation = _zig_argv_aspect_impl,
    attr_aspects = ["upstream", "actual"],
)

def _mode_impl(ctx):
    env = analysistest.begin(ctx)
    argvs = analysistest.target_under_test(env)[_ZigArgvInfo].argvs
    asserts.true(env, len(argvs) > 0, "expected a Zig compile action")
    for argv in argvs:
        modes = [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == "-O"]
        asserts.equals(env, [ctx.attr.mode], modes, "zig argv: " + str(argv))
    return analysistest.end(env)

_mode_attrs = {"mode": attr.string(doc = "The one -O value every Zig compile action must carry.")}

_mode_test = analysistest.make(_mode_impl, attrs = _mode_attrs, extra_target_under_test_aspects = [_zig_argv_aspect], config_settings = _NO_COVERAGE)

_mode_opt_test = analysistest.make(
    _mode_impl,
    attrs = _mode_attrs,
    extra_target_under_test_aspects = [_zig_argv_aspect],
    config_settings = _NO_COVERAGE | {"//command_line_option:compilation_mode": "opt"},
)

_ZigUpstreamRootsInfo = provider(doc = "Output roots of the wrapped target.", fields = {"roots": "sorted list of root paths"})

def _upstream_roots_aspect_impl(_target, ctx):
    """Collects the output roots of the upstream target."""
    dep = ctx.rule.attr.upstream
    if type(dep) == "list":
        dep = dep[0]
    return [_ZigUpstreamRootsInfo(roots = sorted({f.root.path: True for f in dep[DefaultInfo].files.to_list()}.keys()))]

_upstream_roots_aspect = aspect(implementation = _upstream_roots_aspect_impl)

def _shared_configuration_impl(ctx):
    env = analysistest.begin(ctx)
    roots = analysistest.target_under_test(env)[_ZigUpstreamRootsInfo].roots
    asserts.equals(env, [analysistest.target_bin_dir_path(env)], roots)
    return analysistest.end(env)

_shared_configuration_test = analysistest.make(_shared_configuration_impl, extra_target_under_test_aspects = [_upstream_roots_aspect], config_settings = _NO_COVERAGE)

def _failure_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, ctx.attr.message)
    return analysistest.end(env)

_failure_attrs = {"message": attr.string(doc = "Text the analysis failure must contain.")}

_release_fast_failure_test = analysistest.make(
    _failure_impl,
    attrs = _failure_attrs,
    expect_failure = True,
    config_settings = {_ZIG_MODE: "release_fast"},
)

_zigopts_failure_test = analysistest.make(_failure_impl, attrs = _failure_attrs, expect_failure = True)

def _make_variables_impl(ctx):
    return [platform_common.TemplateVariableInfo(ctx.attr.variables)]

zig_make_variables = rule(
    implementation = _make_variables_impl,
    doc = "Supplies make variables to a target through its toolchains attribute.",
    attrs = {"variables": attr.string_dict(doc = "Make variable names and values.")},
)

def zig_mode_test(name, target, mode, size, opt = False):
    """Asserts that every Zig compile action under target passes `-O mode`, under -c opt when opt is set."""
    rule = _mode_opt_test if opt else _mode_test
    rule(name = name, size = size, target_under_test = target, mode = mode)

def zig_release_fast_failure_test(name, target, size):
    """Asserts that target fails analysis under mode release_fast without allow_release_fast."""
    _release_fast_failure_test(name = name, size = size, target_under_test = target, message = "Zig mode release_fast drops safety checks")

def zig_zigopts_failure_test(name, target, size, message = "zigopts set ReleaseFast"):
    """Asserts that target fails analysis on ReleaseFast from zigopts without allow_release_fast."""
    _zigopts_failure_test(name = name, size = size, target_under_test = target, message = message)

def zig_shared_configuration_test(name, target, size):
    """Asserts that the upstream of target builds in the configuration of target."""
    _shared_configuration_test(name = name, size = size, target_under_test = target)
