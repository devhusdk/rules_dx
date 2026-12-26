"""Analysis tests for coverlet coverage on .NET test forwarders."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:defs.bzl", "coverage_subject_settings")

visibility(["//csharp/tests/fixtures/xunit", "//fsharp/tests/fixtures/xunit"])

def _config_content(env):
    for action in analysistest.target_actions(env):
        for output in action.outputs.to_list():
            if output.basename.endswith(".coverlet.cfg"):
                return action.content
    return None

def _links_upstream(env, target, exe):
    """Returns whether exe is the forwarder's link to its upstream test executable."""
    upstream = target.label.name + "_upstream" + exe.basename[len(target.label.name):]
    for action in analysistest.target_actions(env):
        if exe in action.outputs.to_list():
            return [f.basename for f in action.inputs.to_list()] == [upstream]
    return False

def _coverage_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    exe = target[DefaultInfo].files_to_run.executable
    run_env = target[RunEnvironmentInfo].environment if RunEnvironmentInfo in target else {}
    content = _config_content(env)
    if ctx.attr.expect_coverlet:
        asserts.false(env, _links_upstream(env, target, exe), "executable is still the upstream launcher: " + exe.basename)
        asserts.true(env, "DX_COVERLET_CONFIG" in run_env, "DX_COVERLET_CONFIG missing")
        asserts.true(env, content != None, "no coverlet config written")
        if content != None:
            lines = content.splitlines()
            instrumented = [line for line in lines if line.startswith("instrument\t")]
            asserts.equals(env, 2 if ctx.attr.expect_test_assembly else 1, len(instrumented), content)
            asserts.true(env, len([line for line in instrumented if line.endswith("/" + ctx.attr.library + ".dll")]) == 1, content)
            asserts.true(env, all([line.startswith("instrument\t_main/") for line in instrumented]), content)
            asserts.true(env, "coverlet\t" in content, content)
        sources = [f.short_path for f in target[InstrumentedFilesInfo].instrumented_files.to_list()]
        if ctx.attr.expect_test_assembly:
            asserts.true(env, ctx.attr.source in sources and len(sources) > 1, str(sources))
        else:
            asserts.equals(env, [ctx.attr.source], sources)
    else:
        asserts.true(env, _links_upstream(env, target, exe), "executable changed without coverage: " + exe.basename)
        asserts.false(env, "DX_COVERLET_CONFIG" in run_env, "DX_COVERLET_CONFIG set without coverage")
        asserts.equals(env, None, content)
    return analysistest.end(env)

_ATTRS = {
    "library": attr.string(doc = "Expected library name."),
    "source": attr.string(doc = "Expected instrumented source."),
}

def _coverage_test(expect_coverlet, expect_test_assembly = False, config_settings = {}):
    return analysistest.make(
        _coverage_impl,
        attrs = _ATTRS | {
            "expect_coverlet": attr.bool(default = expect_coverlet, doc = "Whether coverlet is expected."),
            "expect_test_assembly": attr.bool(default = expect_test_assembly, doc = "Whether the test assembly and sources are instrumented too."),
        },
        config_settings = config_settings,
    )

_coverage_on_test = _coverage_test(True, config_settings = coverage_subject_settings() | {"//command_line_option:instrument_test_targets": False})

_coverage_on_test_targets_test = _coverage_test(True, expect_test_assembly = True, config_settings = coverage_subject_settings())

_coverage_off_test = _coverage_test(False, config_settings = {"//command_line_option:collect_code_coverage": False})

def dx_dotnet_coverage_tests(name, target, library, source):
    """Asserts a .NET test runs under coverlet only under coverage, instrumenting its own assembly only with instrument_test_targets."""
    _coverage_on_test(name = name + "_on", size = "small", target_under_test = target, library = library, source = source)
    _coverage_on_test_targets_test(name = name + "_on_test_targets", size = "small", target_under_test = target, library = library, source = source)
    _coverage_off_test(name = name + "_off", size = "small", tags = ["no-coverage"], target_under_test = target, library = library, source = source)
    native.test_suite(name = name, tests = [name + "_on", name + "_on_test_targets", name + "_off"])
