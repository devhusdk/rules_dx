"""Analysis tests for hpc LCOV coverage on Haskell test forwarders."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_actions_test")
load("//core:platform_key.bzl", "strip_exe")
load("//core/testing:defs.bzl", "coverage_subject_settings")
load("//tools/testing:analysis_actions.bzl", "launch_descriptor_lines")

visibility(["//haskell/tests/fixtures/coverage"])

def _coverage_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    lines = launch_descriptor_lines(env)
    exe = target[DefaultInfo].files_to_run.executable
    if ctx.attr.expect_lcov:
        asserts.true(env, len(lines) > 0, "no coverage descriptor written")
        asserts.equals(env, target.label.name, strip_exe(exe.basename))
        asserts.true(env, len(lines) >= 6, lines)
        asserts.true(env, lines[0].startswith("program=") and strip_exe(lines[0]).endswith("cli/runtime/dx_runtime"), lines)
        asserts.equals(env, "env=DX_RUNTIME_TOOL\thpc_coverage", lines[1], lines)
        asserts.true(env, lines[2].startswith("path=") and "greeter_test_upstream" in lines[2] and not lines[2].endswith(".sh"), lines)
        asserts.true(env, lines[3].startswith("path=") and strip_exe(lines[3]).endswith("haskell/private/coverage/hpc_lcov_source"), lines)
        asserts.true(env, all([line.startswith("path=") and line.endswith(".mix") for line in lines[4:-1]]), lines)
        asserts.equals(env, "arg=--", lines[-1], lines)
        runfiles = [strip_exe(f.short_path) for f in target[DefaultInfo].default_runfiles.files.to_list()]
        asserts.true(env, "haskell/private/coverage/hpc_lcov_source" in runfiles, str(runfiles))
        asserts.true(env, "cli/runtime/dx_runtime" in runfiles, str(runfiles))
        asserts.true(env, target.label.package + "/" + target.label.name + ".launch" in runfiles, str(runfiles))
    else:
        asserts.equals(env, [], lines)
    return analysistest.end(env)

_coverage_on_test = analysistest.make(
    _coverage_impl,
    attrs = {"expect_lcov": attr.bool(default = True)},
    config_settings = coverage_subject_settings(),
)

_coverage_off_test = analysistest.make(
    _coverage_impl,
    attrs = {"expect_lcov": attr.bool(default = False)},
    config_settings = {"//command_line_option:collect_code_coverage": False},
)

def dx_haskell_coverage_tests(name, target, size):
    """Asserts a Haskell test converts hpc data to LCOV only under coverage."""
    _coverage_on_test(name = name + "_on", size = size, target_under_test = target)
    _coverage_off_test(name = name + "_off", size = size, tags = ["no-coverage"], target_under_test = target)
    native.test_suite(name = name, tests = [name + "_on", name + "_off"])

_C_COVERAGE_FLAGS = ["-fprofile-arcs", "-ftest-coverage", "-fprofile-instr-generate", "-fcoverage-mapping"]

def _stub_flags_impl(env, actions):
    outputs = [f for a in actions if a.mnemonic == "HaskellBuildLibrary" for f in a.inputs.to_list() if f.basename.startswith("extra_args_")]
    asserts.true(env, len(outputs) > 0, "no GHC argument file")
    for action in actions:
        if action.outputs.to_list()[0] not in outputs:
            continue
        args = action.content.splitlines()
        asserts.true(env, any([arg.startswith("-optc") for arg in args]), "no C compiler flags in %s" % args)
        for flag in _C_COVERAGE_FLAGS:
            asserts.false(env, "-optc" + flag in args or "-opta" + flag in args, "%s in %s" % (flag, args))

def _make_stub_flags_test(llvm):
    return platform_actions_test(
        _stub_flags_impl,
        config_settings = {
            "//command_line_option:collect_code_coverage": True,
            "//command_line_option:experimental_use_llvm_covmap": llvm,
            "//command_line_option:instrumentation_filter": "^//haskell/tests/fixtures/coverage",
        },
    )

_gcc_stub_flags_test = _make_stub_flags_test(False)

_llvm_stub_flags_test = _make_stub_flags_test(True)

def haskell_stub_flags_tests(name, library, **kwargs):
    """Asserts GHC gets no C coverage flags, which would put its temporary directory into the objects of an instrumented library."""
    _gcc_stub_flags_test(name = name + "_gcc", size = "small", target_under_test = library, **kwargs)
    _llvm_stub_flags_test(name = name + "_llvm", size = "small", target_under_test = library, **kwargs)
