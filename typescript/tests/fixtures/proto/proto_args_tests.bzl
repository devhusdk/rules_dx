"""Tests of the protoc arguments that generate TypeScript for one proto_library."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core:platform_key.bzl", "path_list_separator")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//typescript/private:proto.bzl", "proto_import_rewrites", "ts_proto_aspect")

visibility("private")

_ActionsInfo = provider(
    doc = "The actions of a proto_library under ts_proto_aspect.",
    fields = {"actions": "List of actions."},
)

def _actions_aspect_impl(target, _ctx):
    return [_ActionsInfo(actions = target.actions)]

_actions_aspect = aspect(
    implementation = _actions_aspect_impl,
    doc = "Records the actions of a proto_library after ts_proto_aspect ran on it.",
    requires = [ts_proto_aspect],
)

def _descriptor_sets_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [action for action in analysistest.target_under_test(env)[_ActionsInfo].actions if action.mnemonic == "TsProto"]
    asserts.equals(env, 1, len(actions))
    argv = actions[0].argv
    flags = [i for i, arg in enumerate(argv) if arg == "--descriptor_set_in"]
    asserts.equals(env, 1, len(flags), "expected one --descriptor_set_in: %s" % argv)
    joined = argv[flags[0] + 1]
    sep = path_list_separator(ctx.attr._exec_os[ExecOsInfo].windows)
    asserts.true(env, len(joined.split(sep)) >= 2, "descriptor sets not joined by '%s': %s" % (sep, joined))
    return analysistest.end(env)

_descriptor_sets_test = analysistest.make(
    _descriptor_sets_impl,
    attrs = {
        "_exec_os": attr.label(
            default = "//cli/exec_os",
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
    },
    extra_target_under_test_aspects = [_actions_aspect],
)

_REWRITES = [
    struct(name = "same root", root = "", dep = "", path = "api/a.proto", want = []),
    struct(name = "same stripped root", root = "pkg/_virtual_imports/p", dep = "pkg/_virtual_imports/p", path = "v1/a.proto", want = []),
    struct(name = "stripped dependency", root = "", dep = "pkg/_virtual_imports/p", path = "v1/a.proto", want = ["./v1/a_pb.js:./pkg/_virtual_imports/p"]),
    struct(name = "stripped importer", root = "pkg/_virtual_imports/p", dep = "", path = "api/a.proto", want = ["./api/a_pb.js:../../../"]),
    struct(name = "both stripped", root = "_virtual_imports/p", dep = "pkg/_virtual_imports/q", path = "v1/a.proto", want = ["./v1/a_pb.js:../../pkg/_virtual_imports/q"]),
    struct(name = "external dependency", root = "", dep = "external/repo+", path = "api/a.proto", want = ["./api/a_pb.js:./external/repo+"]),
]

def proto_args_tests(name, proto):
    """Declares the descriptor set argv test of proto and the import rewrite unit tests."""
    _descriptor_sets_test(name = name + "_descriptor_sets", size = "small", target_under_test = proto)
    starlark_test(
        name = name + "_rewrites",
        size = "small",
        mode = "unit",
        checks = [
            expect_equal(case.name, proto_import_rewrites(case.root, struct(root = case.dep, import_paths = [case.path])), case.want)
            for case in _REWRITES
        ],
    )
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_descriptor_sets",
            ":" + name + "_rewrites",
        ],
    )
