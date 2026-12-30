"""Analysis checks that the Swift and non-Swift deps of one Apple app share one configuration that builds C and C++ with Xcode."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cc/tests:resolved_toolchain.bzl", "APPLE_SUPPORT_TOOLCHAIN_ID", "BuiltCcInfo", "built_cc")

visibility(["//apple/tests/fixtures/swift_app"])

def _shared_impl(ctx):
    env = analysistest.begin(ctx)
    builds = analysistest.target_under_test(env)[BuiltCcInfo].builds.to_list()
    bin_dirs = {}
    for label in ctx.attr.shared:
        found = {b.bin_dir: True for b in builds if b.label == label}
        asserts.true(env, len(found) > 0, "{} is not below the app".format(label))
        for bin_dir in found:
            bin_dirs.setdefault(bin_dir, []).append(label)
    asserts.equals(env, 1, len(bin_dirs), "the deps of one app must share one configuration, got {}".format(bin_dirs))
    toolchains = {b.toolchain_id: True for b in builds if b.bin_dir in bin_dirs and b.toolchain_id}
    asserts.equals(env, {APPLE_SUPPORT_TOOLCHAIN_ID: True}, toolchains, "the configuration of the app must build C and C++ with Xcode")
    return analysistest.end(env)

def _shared_test(compiler):
    return analysistest.make(
        _shared_impl,
        attrs = {"shared": attr.string_list(doc = "Labels below the app that must share one configuration.")},
        config_settings = {str(Label("//cc:" + flag)): compiler for flag in ["compiler", "target_compiler"]},
        extra_target_under_test_aspects = [built_cc],
    )

_gcc_test = _shared_test("gcc")

_llvm_test = _shared_test("llvm")

_msvc_test = _shared_test("msvc")

def apple_cell_config_test(name, target_under_test, shared, **kwargs):
    """Asserts the shared deps of one Apple app share one configuration that builds C and C++ with Xcode, whatever //cc:compiler and //cc:target_compiler say."""
    tests = []
    for compiler, test in [("gcc", _gcc_test), ("llvm", _llvm_test), ("msvc", _msvc_test)]:
        test(
            name = name + "_" + compiler,
            shared = [str(native.package_relative_label(label)) for label in shared],
            target_under_test = target_under_test,
            # Why: needs Xcode's compilers and SDKs, which exist only on macOS.
            target_compatible_with = ["@platforms//os:macos"],
            **kwargs,
        )
        tests.append(":" + name + "_" + compiler)
    native.test_suite(name = name, tests = tests, tags = kwargs.get("tags", []))
