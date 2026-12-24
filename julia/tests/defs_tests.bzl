"""Analysis tests for Julia coverage on test forwarders."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core/testing:defs.bzl", "actions_test", "coverage_subject_settings")
load("//julia/private:defs.bzl", "JULIA_COMPATIBLE_WITH", "JuliaInfo")
load("//tools/testing:analysis_actions.bzl", "file_writes_named")

visibility(["//julia/tests/fixtures/hello"])

def _config_content(env):
    writes = file_writes_named(env, ".julia_coverage.cfg")
    return writes[0].content if writes else None

_JuliaFlagsInfo = provider("The julia_flags of the upstream julia_test.", fields = ["flags"])

def _julia_flags_aspect_impl(_target, ctx):
    if hasattr(ctx.rule.attr, "julia_flags"):
        return [_JuliaFlagsInfo(flags = ctx.rule.attr.julia_flags)]
    upstream = getattr(ctx.rule.attr, "upstream", None)
    if upstream and _JuliaFlagsInfo in upstream:
        return [upstream[_JuliaFlagsInfo]]
    return []

_julia_flags_aspect = aspect(implementation = _julia_flags_aspect_impl, attr_aspects = ["upstream"])

def _coverage_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.true(env, _JuliaFlagsInfo in target, "no upstream julia_flags reached")
    if _JuliaFlagsInfo in target:
        flags = target[_JuliaFlagsInfo].flags
        for strict in ["--depwarn=error", "--warn-overwrite=yes"]:
            asserts.true(env, strict in flags, str(flags))
        if ctx.attr.expect_runner:
            asserts.true(env, "--code-coverage=user" in flags, str(flags))
        else:
            asserts.false(env, "--code-coverage=user" in flags, str(flags))
    run_env = target[RunEnvironmentInfo].environment if RunEnvironmentInfo in target else {}
    content = _config_content(env)
    if ctx.attr.expect_runner:
        asserts.true(env, "DX_JULIA_COVERAGE_CONFIG" in run_env, "DX_JULIA_COVERAGE_CONFIG missing")
        asserts.true(env, content != None, "no coverage config written")
        if content != None:
            asserts.true(env, "source\t" + ctx.attr.source + "\n" in content, content)
            asserts.true(env, "upstream\t" + (target.label.repo_name or ctx.workspace_name) + "/" in content, content)
    else:
        asserts.false(env, "DX_JULIA_COVERAGE_CONFIG" in run_env, "coverage env set without coverage")
        asserts.equals(env, None, content)
    return analysistest.end(env)

_coverage_on_test = analysistest.make(
    _coverage_impl,
    attrs = {"expect_runner": attr.bool(default = True), "source": attr.string()},
    config_settings = coverage_subject_settings(),
    extra_target_under_test_aspects = [_julia_flags_aspect],
)

_coverage_off_test = analysistest.make(
    _coverage_impl,
    attrs = {"expect_runner": attr.bool(default = False), "source": attr.string()},
    config_settings = {"//command_line_option:collect_code_coverage": False},
    extra_target_under_test_aspects = [_julia_flags_aspect],
)

def julia_coverage_test(name, target, source):
    """Asserts a Julia test gets the coverage config listing source under coverage, and only then."""
    _coverage_on_test(name = name, size = "small", target_under_test = target, source = source)
    _coverage_off_test(name = name + "_off", size = "small", target_under_test = target)

def _shared_directories_impl(env, actions):
    copies = {}
    for action in actions:
        for out in action.outputs.to_list():
            if out.is_directory:
                copies[out.path.partition("/share/julia/")[2]] = [
                    f.path.partition("/share/julia/")[2]
                    for f in action.inputs.to_list()
                    if "/share/julia/" in f.path
                ]
    asserts.equals(env, {name: [name] for name in ["Compiler", "base", "stdlib", "terminfo"]}, copies)

_shared_directories_test = actions_test(_shared_directories_impl)

def julia_shared_directories_test(name, target):
    """Asserts the source-built Julia tree copies each shared directory from one input."""
    _shared_directories_test(name = name, size = "small", target_under_test = target)

def _listed_runfiles_impl(ctx):
    env = analysistest.begin(ctx)
    listed = {f.basename: None for f in analysistest.target_under_test(env)[JuliaInfo].runfiles.files.to_list()}
    asserts.true(env, "Manifest.toml" in listed, str(listed.keys()))
    runtime = [name for name in ["julia", "julia.exe", "stdlib"] if name in listed]
    asserts.equals(env, [], runtime)
    return analysistest.end(env)

_listed_runfiles_test = analysistest.make(_listed_runfiles_impl)

def julia_listed_runfiles_test(name, target):
    """Asserts a lockfile test does not list its own Julia runtime, which each start without a runfiles tree would install."""
    _listed_runfiles_test(
        name = name,
        size = "small",
        target_under_test = target,
        target_compatible_with = JULIA_COMPATIBLE_WITH,
    )

def _entrypoint_depot_impl(ctx):
    env = analysistest.begin(ctx)
    runfiles = analysistest.target_under_test(env)[DefaultInfo].default_runfiles.files
    inputs = [action.inputs for action in analysistest.target_actions(env)]
    used = {f.basename: None for f in depset(transitive = [runfiles] + inputs).to_list()}
    asserts.true(env, "RulesJuliaInit.jl" in used)
    asserts.equals(env, ctx.attr.expected, "RulesJuliaInit.depot" in used)
    return analysistest.end(env)

_entrypoint_depot_test = analysistest.make(
    _entrypoint_depot_impl,
    attrs = {"expected": attr.bool(mandatory = True)},
)

def julia_entrypoint_depot_test(name, target, expected):
    """Asserts whether a program builds or ships the compile cache of the entrypoint."""
    _entrypoint_depot_test(
        name = name,
        size = "small",
        expected = expected,
        target_under_test = target,
        target_compatible_with = JULIA_COMPATIBLE_WITH,
    )

def julia_wrapper_contract_tests(name):
    """Declares the Julia wrapper contract tests."""
    dx_wrapper_contract_tests(
        name = name,
        size = "small",
        file_classes = ["julia"],
    )
