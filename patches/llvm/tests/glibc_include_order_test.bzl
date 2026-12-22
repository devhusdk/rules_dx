"""Tests that glibc sources search their own include directories with -I, in glibc's order, ahead of every -isystem directory."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

_GlibcCompilesInfo = provider(
    doc = "Command lines of the glibc compiles under a target.",
    fields = {"compiles": "depset of (repository root, argv) tuples"},
)

_SOURCES = ["/io/fstat64.c", "/csu/init.c"]
_ATTRS = ["actual", "deps", "src", "srcs"]

def _glibc_compiles_impl(target, ctx):
    own = [
        (target.label.workspace_root, tuple(action.argv))
        for action in target.actions
        if action.mnemonic == "CppCompile" and any([arg.endswith(source) for arg in action.argv for source in _SOURCES])
    ]
    transitive = [
        dep[_GlibcCompilesInfo].compiles
        for attr in _ATTRS
        for dep in _as_list(getattr(ctx.rule.attr, attr, None))
        if _GlibcCompilesInfo in dep
    ]
    return [_GlibcCompilesInfo(compiles = depset(own, transitive = transitive))]

def _as_list(value):
    if value == None:
        return []
    if type(value) == "list":
        return value
    return [value]

_glibc_compiles = aspect(
    implementation = _glibc_compiles_impl,
    attr_aspects = _ATTRS,
)

def _flag_values(argv, flag):
    values = []
    for index, arg in enumerate(argv):
        if arg == flag and index + 1 < len(argv):
            values.append(argv[index + 1])
        elif arg.startswith(flag) and arg != flag:
            values.append(arg[len(flag):])
    return values

def _glibc_include_order_test_impl(ctx):
    env = analysistest.begin(ctx)
    compiles = analysistest.target_under_test(env)[_GlibcCompilesInfo].compiles.to_list()
    asserts.true(env, compiles, "no compile of %s under the target" % " or ".join(_SOURCES))
    for root, argv in compiles:
        angled = _flag_values(argv, "-I")
        system = _flag_values(argv, "-isystem")
        own = [root + "/include", root + "/sysdeps/generic", root]
        for directory in own:
            asserts.true(env, directory in angled, "%s is not searched with -I" % directory)
        for directory in own[:-1]:
            asserts.false(env, directory in system, "%s is searched with -isystem" % directory)
        if all([directory in angled for directory in own]):
            asserts.equals(env, own, sorted(own, key = angled.index))
    return analysistest.end(env)

glibc_include_order_test = analysistest.make(
    _glibc_include_order_test_impl,
    extra_target_under_test_aspects = [_glibc_compiles],
)
