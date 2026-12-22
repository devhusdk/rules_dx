"""Tests that go_deps reads the Go files of a module without its path, which writes the whole repository to disk."""

load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load("@gazelle//internal/bzlmod:go_mod.bzl", "deps_from_go_mod", "go_work_from_label")

visibility("private")

_GO_MOD = Label("@gazelle//:go.mod")
_GO_WORK = Label("@gazelle//:go.work")

_REQUIRE = "module example.com/a\ngo 1.24\nrequire example.com/b v1.2.3\n"
_REPLACE = "replace example.com/b => ./b\n"

def _read_by_label_test_impl(ctx):
    env = unittest.begin(ctx)
    module_ctx = struct(read = {_GO_MOD: _REQUIRE, _GO_WORK: "go 1.24\nuse .\n"}.get)

    module_path, deps, _, _ = deps_from_go_mod(module_ctx, _GO_MOD)
    asserts.equals(env, "example.com/a", module_path)
    asserts.equals(env, ["example.com/b"], [dep.path for dep in deps])

    go_work = go_work_from_label(module_ctx, _GO_WORK)
    asserts.equals(env, [_GO_MOD], [tag.go_mod for tag in go_work.from_file_tags])
    return unittest.end(env)

read_by_label_test = unittest.make(_read_by_label_test_impl)

def _local_replace_test_impl(ctx):
    env = unittest.begin(ctx)
    module_ctx = struct(
        path = {_GO_MOD: struct(dirname = struct(get_child = "/module/{}".format))}.get,
        read = {_GO_MOD: _REQUIRE + _REPLACE}.get,
    )

    _, _, replace_map, _ = deps_from_go_mod(module_ctx, _GO_MOD)
    asserts.equals(env, ["/module/./b"], [replace.local_path for replace in replace_map.values()])
    return unittest.end(env)

local_replace_test = unittest.make(_local_replace_test_impl)
