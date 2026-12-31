"""Analysis tests that the Swift toolchain resolved for an exec platform and a Linux target does not change."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//tools/testing/conformance:resolution.bzl", "resolution_forward_args", "resolution_suite")

visibility("private")

_TYPE = "@rules_swift//toolchains:toolchain_type"

ResolvedInfo = provider(doc = "The Swift archive roots a platform pair resolves to.", fields = {"exec_root": "Root of the tools.", "libraries": "Names of the libraries of the dynamic runtime.", "target_flags": "Link flags of the runtime."})

def _resolved_impl(ctx):
    info = ctx.toolchains[_TYPE].swift_toolchain
    linker_inputs = info.dynamic_runtime_cc_info.linking_context.linker_inputs.to_list()
    return [ResolvedInfo(
        exec_root = info.root_dir,
        libraries = [library.dynamic_library.basename for linker_input in linker_inputs for library in linker_input.libraries if library.dynamic_library],
        target_flags = [flag for linker_input in linker_inputs for flag in linker_input.user_link_flags],
    )]

_resolved = rule(
    implementation = _resolved_impl,
    doc = "Reports the Swift toolchain resolved for its exec and target platform.",
    toolchains = [_TYPE],
)

_forward = rule(
    doc = "Forwards the resolved toolchains built for an exec and target platform.",
    **resolution_forward_args(ResolvedInfo),
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    resolved = analysistest.target_under_test(env)[ResolvedInfo]
    asserts.equals(env, ctx.attr.exec_root + "/usr", resolved.exec_root)
    asserts.true(env, [flag for flag in resolved.target_flags if ctx.attr.target_root in flag], "no target runtime flag: " + str(resolved.target_flags))
    for name in ["libswiftCore.so", "libcurl.so.4", "libxml2.so.2"]:
        asserts.equals(env, [name], [library for library in resolved.libraries if library == name], "the dynamic runtime does not hold " + name + " once")
    if ctx.attr.exec_root != ctx.attr.target_root:
        asserts.equals(env, [], [flag for flag in resolved.target_flags if ctx.attr.exec_root in flag], "the runtime links the exec platform")
    return analysistest.end(env)

_test = analysistest.make(
    _test_impl,
    attrs = {
        "exec_root": attr.string(mandatory = True, doc = "Root of the Swift archive of the exec platform."),
        "target_root": attr.string(mandatory = True, doc = "Root of the Swift archive of the target platform."),
    },
)

_ARCHIVES = {"linux_arm64": "linux_aarch64", "linux_x86_64": "linux_x86_64", "macos_arm64": "macos_aarch64"}
_TARGETS = ["linux_arm64", "linux_x86_64"]

def swift_resolution_tests(name, size):
    """Declares one test per exec platform and Linux target that checks the Swift toolchain it resolves to; only the host pair runs without --//config:cross_tests."""
    resolution_suite(name, _resolved, _forward, _test, [
        {
            "name": "{}_to_{}".format(exec_platform, platform),
            "subject": {"exec_platform": "//tools/platforms:" + exec_platform, "platform": "//tools/platforms:" + platform},
            "test": {
                "exec_root": Label("@dx_swift_" + exec_archive + "//:files").repo_root,
                "target_root": Label("@dx_swift_" + _ARCHIVES[platform] + "//:files").repo_root,
            },
            "compatible_with": ["@platforms//os:linux"] + cross_tests_compatible_with(exec_platform if exec_platform == platform else None),
        }
        for exec_platform, exec_archive in _ARCHIVES.items()
        for platform in _TARGETS
    ], size)
