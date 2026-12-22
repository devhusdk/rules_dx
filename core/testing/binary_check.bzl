"""A fake platform check and a wrapped program without a compiler, for tests of the check of linked programs."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_wrap_binary")
load("//core/exec:binary_check.bzl", "binary_check_toolchains")

visibility(["//apple/tests", "//cc/tests", "//core/testing", "//core/tests", "//rust/tests", "//swift/tests"])

def _link_program(actions, report, binary):
    actions.symlink(output = report, target_file = binary)

def _fake_binary_check_impl(_ctx):
    return [platform_common.ToolchainInfo(check = _link_program)]

fake_binary_check = rule(
    implementation = _fake_binary_check_impl,
    doc = "A check for every platform whose report is a link to the program.",
)

FAKE_BINARY_CHECK_SETTINGS = {
    "//command_line_option:extra_toolchains": [str(Label("//core/testing:fake_binary_check_toolchain"))],
}

def _program_impl(ctx):
    program = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.write(program, "", is_executable = True)
    stamp = ctx.actions.declare_file(ctx.label.name + ".stamp")
    ctx.actions.write(stamp, "")
    return [
        DefaultInfo(executable = program),
        OutputGroupInfo(_validation = depset([stamp]), program = depset([program])),
    ]

_program = rule(
    implementation = _program_impl,
    doc = "Writes an empty program and its own validation output.",
    executable = True,
)

_program_forward = dx_executable_forward_rule(
    dx_language_spec(what = "program_subject", quality_specs = [], allow_files = False),
    "executable",
    dx_forward_spec(toolchains = binary_check_toolchains()),
)

def program_subject(name, **kwargs):
    """Declares a wrapped program that needs no compiler, so it builds for every platform on every host."""
    dx_wrap_binary(name, _program, _program_forward, None, tags = ["manual"], **kwargs)

def validation_actions(env):
    """Returns the actions of the target under test that write one of its validation outputs."""
    target = analysistest.target_under_test(env)
    outputs = getattr(target[OutputGroupInfo], "_validation", depset()).to_list() if OutputGroupInfo in target else []
    return [
        action
        for action in analysistest.target_actions(env)
        if any([file in outputs for file in action.outputs.to_list()])
    ]

def _checked_impl(ctx):
    env = analysistest.begin(ctx)
    checked = [file.owner.name for action in validation_actions(env) for file in action.inputs.to_list()]
    asserts.equals(env, [analysistest.target_under_test(env).label.name + "_upstream"], checked)
    return analysistest.end(env)

_checked_test = analysistest.make(_checked_impl, config_settings = FAKE_BINARY_CHECK_SETTINGS)

def program_check_tests(name, programs):
    """Checks that each wrapper hands the program its upstream links to the check of the platform."""
    tests = []
    for program in programs:
        test = "{}_{}".format(name, native.package_relative_label(program).name)
        _checked_test(name = test, size = "small", target_under_test = program)
        tests.append(":" + test)
    native.test_suite(name = name, tests = tests)
