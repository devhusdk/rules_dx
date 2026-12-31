"""Analysis test that zig translate-c gets no include directory that names the user."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:target_toolchain.bzl", "TARGET_TOOLCHAINS", "target_toolchains")
load("//core/testing:defs.bzl", "target_test")

visibility(["//zig/tests/fixtures/zig_app/digest"])

_TranslateCInfo = provider(doc = "Command lines of the ZigTranslateC actions under one wrapper.", fields = {"argvs": "list of argv lists"})

def _translate_c_aspect_impl(target, ctx):
    """Collects the ZigTranslateC argv of the target and the wrapped targets under it."""
    argvs = [list(a.argv) for a in target.actions if a.mnemonic == "ZigTranslateC"]
    for attr in ("upstream", "actual"):
        dep = getattr(ctx.rule.attr, attr, None)
        if type(dep) == "list":
            dep = dep[0]
        if dep and _TranslateCInfo in dep:
            argvs.extend(dep[_TranslateCInfo].argvs)
    return [_TranslateCInfo(argvs = argvs)]

_translate_c_aspect = aspect(
    implementation = _translate_c_aspect_impl,
    attr_aspects = ["upstream", "actual"],
)

def _include_dirs_impl(env, target):
    argvs = target[_TranslateCInfo].argvs
    asserts.true(env, len(argvs) > 0, "expected a ZigTranslateC action")
    for argv in argvs:
        dirs = [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == "-idirafter"]
        asserts.equals(
            env,
            ["/Applications/", "/Library/", "/Users/someone/Xcode.app/Contents/Developer"],
            [path for path in dirs if path.startswith("/")],
            "include directories of the C++ toolchain",
        )

zig_translate_c_include_dirs_test = target_test(
    _include_dirs_impl,
    config_settings = {TARGET_TOOLCHAINS: target_toolchains(["//core/tests/target_toolchains:external_xcode_locations"])},
    extra_target_under_test_aspects = [_translate_c_aspect],
)
