"""Unit tests for the shared proto path helpers."""

load("//core/proto:paths.bzl", "proto_import_paths", "proto_out_dir", "proto_root")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("private")

_BIN = "bazel-out/k8-fastbuild/bin"

_CASES = [
    struct(name = "root package source", file_root = "", path = "a.proto", source_root = ".", import_path = "a.proto", root = "", out = _BIN),
    struct(name = "root package source with an empty source root", file_root = "", path = "a.proto", source_root = "", import_path = "a.proto", root = "", out = _BIN),
    struct(name = "root package generated source", file_root = _BIN, path = _BIN + "/a.proto", source_root = ".", import_path = "a.proto", root = "", out = _BIN),
    struct(name = "root package stripped source", file_root = _BIN, path = _BIN + "/_virtual_imports/p/a.proto", source_root = _BIN + "/_virtual_imports/p", import_path = "a.proto", root = "_virtual_imports/p", out = _BIN + "/_virtual_imports/p"),
    struct(name = "package source", file_root = "", path = "pkg/v1/a.proto", source_root = ".", import_path = "pkg/v1/a.proto", root = "", out = _BIN),
    struct(name = "package generated source", file_root = _BIN, path = _BIN + "/pkg/a.proto", source_root = ".", import_path = "pkg/a.proto", root = "", out = _BIN),
    struct(name = "package stripped source", file_root = _BIN, path = _BIN + "/pkg/_virtual_imports/p/v1/a.proto", source_root = _BIN + "/pkg/_virtual_imports/p", import_path = "v1/a.proto", root = "pkg/_virtual_imports/p", out = _BIN + "/pkg/_virtual_imports/p"),
    struct(name = "source root without the output directory", file_root = _BIN, path = _BIN + "/pkg/_virtual_imports/p/a.proto", source_root = "pkg/_virtual_imports/p", import_path = "a.proto", root = "pkg/_virtual_imports/p", out = _BIN + "/pkg/_virtual_imports/p"),
    struct(name = "external source", file_root = "", path = "external/repo+/pkg/a.proto", source_root = "external/repo+", import_path = "pkg/a.proto", root = "external/repo+", out = _BIN + "/external/repo+"),
]

def proto_unit_tests(name):
    """Declares unit tests for the shared proto path helpers."""
    checks = []
    for case in _CASES:
        info = struct(
            direct_sources = [struct(path = case.path, root = struct(path = case.file_root))],
            proto_source_root = case.source_root,
        )
        checks.append(expect_equal(case.name + " import path", proto_import_paths(info), [case.import_path]))
        checks.append(expect_equal(case.name + " root", proto_root(_BIN, info), case.root))
        checks.append(expect_equal(case.name + " output directory", proto_out_dir(_BIN, info), case.out))
    starlark_test(
        name = name,
        mode = "unit",
        checks = checks,
    )
