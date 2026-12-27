"""Checks what a real typecheck tool printed, read from the capture its exec action writes."""

load("//core:native_test.bzl", "native_test")
load("//core/quality/testdata:all_languages.bzl", "real_lua_typecheck_aspect")
load("//core/quality/testdata:check_target_results.bzl", "check_args")
load("//core/quality/testdata:runner_matrix_tests.bzl", "compatible")
load("//core/testing:config_subject.bzl", "SubjectResultsInfo", "config_results")

visibility("private")

_CapturesInfo = provider(
    doc = "Captures of a target's quality exec actions.",
    fields = {"captures": "Depset of the capture files."},
)

def _captures_aspect_impl(target, _ctx):
    """Collects the outputs of the exec actions other aspects declared on target."""
    return [_CapturesInfo(captures = depset(transitive = [
        action.outputs
        for action in target.actions
        if action.mnemonic.startswith("DxRealQuality")
    ]))]

_captures_aspect = aspect(
    implementation = _captures_aspect_impl,
    doc = "Collects the captures of a target's quality exec actions.",
    requires = [real_lua_typecheck_aspect],
)

def _captures_impl(ctx):
    return [SubjectResultsInfo(results = ctx.attr.target[_CapturesInfo].captures)]

_lua_typecheck_captures = rule(
    implementation = _captures_impl,
    doc = "Carries the captures of the Lua typecheck of target.",
    attrs = {
        "target": attr.label(
            doc = "Target to typecheck.",
            aspects = [_captures_aspect],
            mandatory = True,
        ),
    },
)

def lua_typecheck_capture_test(name, target, config, contains, **flags):
    """Declares a test that greps the capture of the real Lua typecheck of target under config."""
    _lua_typecheck_captures(name = name + "_subject", target = target, tags = ["manual"], testonly = True)
    config_results(
        name = name + "_captures",
        config = config,
        subject = name + "_subject",
        tags = ["manual"],
        testonly = True,
    )
    native_test(
        name = name,
        size = "small",
        src = "//core/quality:real_result_check",
        args = ["$(rootpaths :" + name + "_captures)"] + check_args(contains, []),
        data = [":" + name + "_captures"],
        tags = ["no-coverage"],
        target_compatible_with = compatible(flags),
    )
