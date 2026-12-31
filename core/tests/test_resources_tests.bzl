"""Tests that the resource tags of a wrapped test reserve for its test action, and that those of a binary stay on its build actions."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:families/text.bzl", "real_text_lint_aspect")
load("//core/shell:defs.bzl", "shell_test")
load("//core/testing:defs.bzl", "target_test")
load("//javascript:defs.bzl", "deno_test")
load("//rego:defs.bzl", "rego_test")

visibility("private")

_BUILD = "TestResourcesBuild"

def _program_impl(ctx):
    program = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.run_shell(outputs = [program], command = "touch " + program.path, mnemonic = _BUILD)
    return [DefaultInfo(executable = program)]

_ATTRS = {"srcs": attr.label_list(allow_files = True)}

_stub_test = rule(implementation = _program_impl, test = True, attrs = _ATTRS)

_stub_binary = rule(implementation = _program_impl, executable = True, attrs = _ATTRS)

_LANGUAGE = dx_language_spec(what = "test_resources_subject", quality_specs = [("text", ["txt"])], allow_files = [".txt"])

_forward_test = dx_executable_forward_rule(_LANGUAGE, "test", dx_forward_spec())

_forward_binary = dx_executable_forward_rule(_LANGUAGE, "executable", dx_forward_spec())

def _reservations(requirements):
    return sorted([key for key in requirements or {} if key.startswith(("cpu:", "resources:"))])

def _check(env, target):
    actions = [action for action in target.actions if action.mnemonic != "TestRunner"]
    for mnemonic in env.ctx.attr.mnemonics:
        found = [_reservations(action.execution_info) for action in actions if action.mnemonic == mnemonic]
        asserts.true(env, found, "no {} action in {}".format(mnemonic, [action.mnemonic for action in actions]))
        for reservations in found:
            asserts.equals(env, env.ctx.attr.build, reservations, mnemonic)
    requirements = target[testing.ExecutionInfo].requirements if testing.ExecutionInfo in target else {}
    asserts.equals(env, env.ctx.attr.test, _reservations(requirements), "test action")

_reservations_test = target_test(
    _check,
    attrs = {
        "build": attr.string_list(doc = "The reservations of each build, plan and parse action."),
        "mnemonics": attr.string_list(doc = "The actions the target must have.", mandatory = True),
        "test": attr.string_list(doc = "The reservations of the test action."),
    },
    extra_target_under_test_aspects = [real_text_lint_aspect],
)

_MEMORY = "resources:memory:1408"

def test_resources_tests(name):
    """Declares a test and a binary with resource tags, and checks which of their actions reserve them."""
    tags = [_MEMORY, "resources:cpu:2", "resources:fake_device:1", "manual"]
    dx_wrap_test(name + "_test", _stub_test, _forward_test, ["wrapper_forward_src.txt"], tags = tags)
    dx_wrap_binary(name + "_binary", _stub_binary, _forward_binary, ["wrapper_forward_src.txt"], tags = tags)
    deno_test(name = name + "_deno", srcs = ["test_resources_subject.ts"], tags = tags)
    rego_test(name = name + "_rego", srcs = ["test_resources_subject_test.rego"], tags = tags)
    shell_test(name = name + "_shell", srcs = ["test_resources_subject.sh"], tags = tags)
    quality = ["DxQualityPlan", "DxQualityParse"]
    reserved = ["resources:cpu:2", "resources:fake_device:1", _MEMORY]
    cases = {
        "binary_build": (name + "_binary_upstream", [_BUILD], [_MEMORY, "resources:fake_device:1"], []),
        "deno_checks": (name + "_deno", quality, [], reserved),
        "rego_checks": (name + "_rego", quality, [], reserved),
        "shell_checks": (name + "_shell_sources", quality, [], []),
        "shell_reserves": (name + "_shell", [], [], reserved),
        "test_build": (name + "_test_upstream", [_BUILD], [], []),
        "test_checks": (name + "_test", quality, [], reserved),
    }
    for case, (target, mnemonics, build, test) in cases.items():
        _reservations_test(
            name = name + "_" + case,
            size = "small",
            build = sorted(build),
            mnemonics = mnemonics,
            target_under_test = ":" + target,
            test = sorted(test),
        )
    native.test_suite(name = name, tests = [":" + name + "_" + case for case in cases])
