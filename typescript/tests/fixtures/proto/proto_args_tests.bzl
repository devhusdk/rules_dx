"""Tests of the protoc arguments that generate TypeScript for one proto_library."""

load("@aspect_rules_js//js:providers.bzl", "js_info")
load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core:failure_test.bzl", "failure_test")
load("//core:platform_key.bzl", "path_list_separator")
load("//core/testing:defs.bzl", "expect_equal", "fake_file", "starlark_test")
load("//typescript:proto.bzl", "typescript_proto_library")
load("//typescript/private:proto.bzl", "proto_import_rewrites", "runtime_link_dirs", "runtime_reaches", "ts_proto_aspect")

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

_LINKS = [
    struct(name = "the root package", package = "", repo = "", proto = "//app/api:api_proto", want = True),
    struct(name = "the package of the proto", package = "app/api", repo = "", proto = "//app/api:api_proto", want = True),
    struct(name = "a package above the proto", package = "app", repo = "", proto = "//app/api:api_proto", want = True),
    struct(name = "a package below the proto", package = "app/api/web", repo = "", proto = "//app/api:api_proto", want = False),
    struct(name = "a package beside the proto", package = "web", repo = "", proto = "//app/api:api_proto", want = False),
    struct(name = "a package whose name starts the proto's", package = "app/ap", repo = "", proto = "//app/api:api_proto", want = False),
    struct(name = "the root package for an external proto", package = "", repo = "", proto = "@@other+//api:api_proto", want = True),
    struct(name = "a package below the root for an external proto", package = "api", repo = "", proto = "@@other+//api:api_proto", want = False),
    struct(name = "the module of an external proto", package = "", repo = "other+", proto = "@@other+//api:api_proto", want = False),
]

def _runtime_found(link, proto):
    root = "bazel-out/k8-fastbuild/bin"
    path = "/".join([part for part in [root, "external/" + link.repo if link.repo else "", link.package, "node_modules/@bufbuild/protobuf"] if part])
    file = fake_file(path = path, root = struct(path = root), owner = struct(repo_name = link.repo))
    return runtime_reaches(Label(proto), runtime_link_dirs(struct(repo_name = ""), [file]))

def _nested_link_impl(ctx):
    link = ctx.actions.declare_file("nested/node_modules/@bufbuild/protobuf")
    ctx.actions.write(link, "")
    return [js_info(target = ctx.label, npm_sources = depset([link]))]

_nested_link = rule(
    implementation = _nested_link_impl,
    doc = "Links @bufbuild/protobuf below the package, where modules of the package do not look.",
)

def proto_args_tests(name, proto):
    """Declares the descriptor set argv test of proto, and the tests of the import rewrites and of where @bufbuild/protobuf has to be linked."""
    _descriptor_sets_test(name = name + "_descriptor_sets", size = "small", target_under_test = proto)
    _nested_link(name = name + "_nested_link", tags = ["manual"])
    typescript_proto_library(
        name = name + "_unreachable_runtime",
        proto = proto,
        tags = ["manual"],
        deps = [":" + name + "_nested_link"],
    )
    failure_test(
        name = name + "_unreachable_runtime_test",
        target = ":" + name + "_unreachable_runtime",
        expected_failure_substring = "Node cannot find @bufbuild/protobuf",
    )
    starlark_test(
        name = name + "_links",
        size = "small",
        mode = "unit",
        checks = [expect_equal("linked in " + case.name, _runtime_found(case, case.proto), case.want) for case in _LINKS],
    )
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
            ":" + name + "_links",
            ":" + name + "_rewrites",
            ":" + name + "_unreachable_runtime_test",
        ],
    )
