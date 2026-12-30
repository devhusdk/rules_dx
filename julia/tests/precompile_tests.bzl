"""Test rules for the precompile step and the JuliaInfo of Julia libraries."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_julia//julia:julia_info.bzl", "JuliaInfo")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core:platform_analysistest.bzl", "platform_actions_test")
load("//core:platform_key.bzl", "except_on")
load("//julia/private:defs.bzl", "JULIA_COMPATIBLE_WITH")
load("//julia/private/runtime:defs.bzl", "SOURCE_EXEC_COMPATIBLE_WITH")

visibility(["//julia/tests", "//julia/tests/fixtures/hello"])

def _precompile_impl(ctx):
    env = analysistest.begin(ctx)
    actions = analysistest.target_actions(env)
    mnemonics = [a.mnemonic for a in actions]
    asserts.true(env, "JuliaPrecompile" in mnemonics, "no JuliaPrecompile action, got: " + ", ".join(mnemonics))
    if ctx.attr.package:
        precompiles = [a for a in actions if a.mnemonic == "JuliaPrecompile"]
        asserts.equals(env, 1, len(precompiles))
        if precompiles:
            argv = precompiles[0].argv
            asserts.true(env, "--package" in argv, "no --package in " + str(argv))
            if "--package" in argv:
                asserts.equals(env, ctx.attr.package, argv[argv.index("--package") + 1])
    return analysistest.end(env)

_precompile_test = analysistest.make(
    _precompile_impl,
    attrs = {"package": attr.string()},
)

def julia_precompile_test(name, target, package = ""):
    """Asserts the upstream julia_library target runs a JuliaPrecompile action."""
    _precompile_test(
        name = name,
        size = "small",
        target_under_test = target,
        package = package,
        target_compatible_with = JULIA_COMPATIBLE_WITH,
    )

def _precompile_cpu_target_impl(ctx):
    env = analysistest.begin(ctx)
    expected = ctx.attr.cpu_target or ctx.attr._toolchain[platform_common.ToolchainInfo].cpu_target
    actual = [a.env.get("JULIA_CPU_TARGET") for a in analysistest.target_actions(env) if a.mnemonic == "JuliaPrecompile"]
    asserts.equals(env, [expected], actual)
    return analysistest.end(env)

_precompile_cpu_target_test = analysistest.make(
    _precompile_cpu_target_impl,
    attrs = {
        "cpu_target": attr.string(),
        "_toolchain": attr.label(default = Label("@rules_julia//julia:current_julia_toolchain")),
    },
)

def julia_precompile_cpu_target_test(name, target, cpu_target = ""):
    """Asserts target precompiles for cpu_target, or for the CPU targets of the toolchain when it is empty."""
    _precompile_cpu_target_test(
        name = name,
        size = "small",
        target_under_test = target,
        cpu_target = cpu_target,
        target_compatible_with = JULIA_COMPATIBLE_WITH,
    )

def _forwarded_info_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[JuliaInfo]
    asserts.true(env, bool(info.entry), "empty entry")
    asserts.equals(env, ctx.attr.package + ".jl", info.entry.basename)
    return analysistest.end(env)

_forwarded_info_test = analysistest.make(
    _forwarded_info_impl,
    attrs = {"package": attr.string()},
)

def julia_forwarded_info_test(name, target, package):
    """Asserts the dx julia_library forwards JuliaInfo with the module name."""
    _forwarded_info_test(
        name = name,
        size = "small",
        target_under_test = target,
        package = package,
        target_compatible_with = JULIA_COMPATIBLE_WITH,
    )

def _not_precompiled(env, actions):
    asserts.false(env, "JuliaPrecompile" in [action.mnemonic for action in actions], "a library is precompiled for another platform than the one that runs Julia")

def _for_platform(platform):
    return {"//command_line_option:platforms": [str(Label("//tools/platforms:" + platform))]}

_not_precompiled_linux_arm64_test = platform_actions_test(_not_precompiled, config_settings = _for_platform("linux_arm64"))
_not_precompiled_linux_x86_64_test = platform_actions_test(_not_precompiled, config_settings = _for_platform("linux_x86_64"))
_no_image_linux_arm64_test = failure_test_rule(_for_platform("linux_arm64"))
_no_image_linux_x86_64_test = failure_test_rule(_for_platform("linux_x86_64"))

_CROSS_TESTS = {
    "linux_arm64": (_not_precompiled_linux_arm64_test, _no_image_linux_arm64_test),
    "linux_x86_64": (_not_precompiled_linux_x86_64_test, _no_image_linux_x86_64_test),
}

def julia_cross_build_tests(name, library, standalone):
    """Asserts that on every host but the target platform's, library has no JuliaPrecompile action and the system image of standalone fails analysis."""
    tests = []
    for platform, (not_precompiled_test, no_image_test) in _CROSS_TESTS.items():
        shared = {
            "size": "small",
            # Why: the target platform itself is no cross build, and its toolchain needs a Linux host while its libraries are unpublished.
            "target_compatible_with": except_on([Label("//core/platforms:" + platform)]) + JULIA_COMPATIBLE_WITH + SOURCE_EXEC_COMPATIBLE_WITH[platform],
            "testonly": True,
        }
        not_precompiled_test(
            name = "{}_library_{}".format(name, platform),
            target_under_test = library,
            **shared,
        )
        no_image_test(
            name = "{}_image_{}".format(name, platform),
            expected_failure_substring = "the execution platform cannot run it",
            target_under_test = standalone,
            **shared,
        )
        tests += ["{}_{}_{}".format(name, kind, platform) for kind in ["library", "image"]]
    native.test_suite(name = name, tests = tests)

def _julia_depots_impl(ctx):
    return [DefaultInfo(files = ctx.attr.library[JuliaInfo].depots)]

julia_depots = rule(
    implementation = _julia_depots_impl,
    doc = "The precompile depots of a julia_library and its deps, as files.",
    attrs = {"library": attr.label(mandatory = True, providers = [JuliaInfo], doc = "The library whose depots to expose.")},
)
