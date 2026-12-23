"""Analysis test that zig translate-c gets no include directory of the host."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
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

def _is_absolute(path):
    return path[:1] in ["/", "\\"] or path[1:2] == ":"

def _include_dirs_impl(env, target):
    argvs = target[_TranslateCInfo].argvs
    asserts.true(env, len(argvs) > 0, "expected a ZigTranslateC action")
    for argv in argvs:
        dirs = [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == "-isystem"]
        asserts.equals(env, [], [path for path in dirs if _is_absolute(path)], "include directories of the host")

zig_translate_c_include_dirs_test = target_test(_include_dirs_impl, extra_target_under_test_aspects = [_translate_c_aspect])
