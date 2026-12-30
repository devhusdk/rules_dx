"""Analysis tests of the cargo_build_script actions: coverage env, host pkg-config and the execroot prefix map."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:defs.bzl", "coverage_subject_settings")

visibility(["//rust/tests/fixtures/native_call"])

_BuildScriptRunsInfo = provider(
    doc = "The CargoBuildScriptRun actions of a target and of its direct deps.",
    fields = {"deps": "Actions of the direct deps.", "own": "Actions of the target."},
)

def _build_script_runs_impl(target, ctx):
    deps = []
    for dep in getattr(ctx.rule.attr, "deps", []):
        if _BuildScriptRunsInfo in dep:
            deps.extend(dep[_BuildScriptRunsInfo].own)
    own = [a for a in target.actions if a.mnemonic == "CargoBuildScriptRun"]
    return [_BuildScriptRunsInfo(deps = deps, own = own)]

build_script_runs_aspect = aspect(
    implementation = _build_script_runs_impl,
    attr_aspects = ["deps"],
    doc = "Collects the build script runs of a crate, whose private build script target is a dep.",
)

def build_script_runs(env):
    """Returns the CargoBuildScriptRun actions of the target under test and of its direct deps."""
    info = analysistest.target_under_test(env)[_BuildScriptRunsInfo]
    return info.own + info.deps

def build_script_env(action):
    """Returns the environment a CargoBuildScriptRun action gives the build script, including the path mapped `--env=KEY=VALUE` arguments of the runner."""
    env = dict(action.env)
    for arg in action.argv:
        if arg.startswith("--env="):
            key, _, value = arg.removeprefix("--env=").partition("=")
            env[key] = value
    return env

def _raw_impl(ctx):
    env = analysistest.begin(ctx)
    runs = build_script_runs(env)
    asserts.equals(env, 1, len(runs), "CargoBuildScriptRun actions")
    for action in runs:
        asserts.false(env, "GCOV_GCNO_FILE" in build_script_env(action), "CargoBuildScriptRun env sets GCOV_GCNO_FILE")
    return analysistest.end(env)

_raw_build_script_coverage_env_test = analysistest.make(
    _raw_impl,
    extra_target_under_test_aspects = [build_script_runs_aspect],
    config_settings = coverage_subject_settings(),
)

def raw_build_script_coverage_env_test(name, target_under_test, size, **kwargs):
    """Fails when the CargoBuildScriptRun action of target_under_test sets GCOV_GCNO_FILE under coverage."""
    _raw_build_script_coverage_env_test(name = name, target_under_test = target_under_test, size = size, **kwargs)

def _env_impl(ctx):
    env = analysistest.begin(ctx)
    runs = build_script_runs(env)
    asserts.equals(env, 1, len(runs), "CargoBuildScriptRun actions")
    for action in runs:
        asserts.equals(env, ctx.attr.expected, build_script_env(action).get(ctx.attr.variable, ""), ctx.attr.variable + " of CargoBuildScriptRun")
    return analysistest.end(env)

_raw_build_script_env_test = analysistest.make(
    _env_impl,
    attrs = {
        "expected": attr.string(mandatory = True),
        "variable": attr.string(mandatory = True),
    },
    extra_target_under_test_aspects = [build_script_runs_aspect],
)

def raw_build_script_env_test(name, target_under_test, variable, expected, size, **kwargs):
    """Fails when the CargoBuildScriptRun action of target_under_test does not set variable to expected, where "" means unset."""
    _raw_build_script_env_test(name = name, target_under_test = target_under_test, variable = variable, expected = expected, size = size, **kwargs)

def _prefix_map_impl(ctx):
    env = analysistest.begin(ctx)
    runs = build_script_runs(env)
    asserts.equals(env, 1, len(runs), "CargoBuildScriptRun actions")
    for action in runs:
        for name in ["CFLAGS", "CXXFLAGS"]:
            flags = build_script_env(action).get(name, "").split(" ")
            asserts.true(env, any([flag.endswith("-ffile-prefix-map=${pwd}=.") for flag in flags]), name + " lacks the execroot prefix map")
    return analysistest.end(env)

_raw_build_script_prefix_map_test = analysistest.make(_prefix_map_impl, extra_target_under_test_aspects = [build_script_runs_aspect])

def raw_build_script_prefix_map_test(name, target_under_test, size, **kwargs):
    """Fails when the CargoBuildScriptRun action of target_under_test leaves the sandbox path in cc-rs objects."""
    _raw_build_script_prefix_map_test(name = name, target_under_test = target_under_test, size = size, **kwargs)
