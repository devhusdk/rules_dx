"""Tests for protos outside the package of the generating rule."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("@protobuf//bazel:py_proto_library.bzl", "py_proto_library")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//csharp:proto.bzl", "csharp_proto_library")
load("//python:defs.bzl", "python_test")
load("//python:grpc.bzl", "python_grpc_library")
load("//typescript:defs.bzl", "typescript_test")
load("//typescript:proto.bzl", "typescript_proto_library")

visibility("private")

_ACCOUNT_PROTO = "//typescript/tests/fixtures/proto:account_proto"

def proto_package_tests(name):
    """Instantiates the tests that generate C#, Python and TypeScript from a proto_library in another package. The Python and TypeScript proto imports one from a third package, and two targets generate from it."""
    csharp_proto_library(
        name = name + "_cs",
        proto = "//typescript/tests/fixtures/proto:user_proto",
        deps = ["@nuget//google.protobuf"],
        testonly = True,
    )
    build_test(name = name + "_cs_test", targets = [":" + name + "_cs"])
    py_proto_library(
        name = name + "_py_proto",
        testonly = True,
        deps = [_ACCOUNT_PROTO],
    )
    stubs = []
    modules = []
    for suffix in ["", "_again"]:
        python_grpc_library(
            name = name + "_py" + suffix,
            proto = _ACCOUNT_PROTO,
            py_proto = ":" + name + "_py_proto",
            testonly = True,
        )
        stubs.append(":" + name + "_py" + suffix)
        typescript_proto_library(
            name = name + "_ts" + suffix,
            testonly = True,
            proto = _ACCOUNT_PROTO,
            deps = ["//:node_modules/@bufbuild/protobuf"],
        )
        modules.append(":" + name + "_ts" + suffix)
    starlark_test(
        name = name + "_py_srcs_private_test",
        size = "small",
        checks = [
            expect_equal(
                "only the package of python_grpc_library sees its generated sources",
                list(native.existing_rule(name + "_py_srcs")["visibility"]),
                ["//visibility:private"],
            ),
        ],
        mode = "unit",
    )
    python_test(
        name = name + "_py_test",
        size = "small",
        srcs = ["other_package_test.py"],
        dep_group = "grpc-tests",
        x86_64_on_windows_arm64 = True,
        deps = stubs + [
            ":" + name + "_py_proto",
            "//gazelle/protobuf/tests/roundtrip/api/v1:v1_py_proto",
            "@pypi//coverage",
            "@pypi//grpcio",
            "@pypi//pytest",
        ],
    )
    typescript_test(
        name = name + "_ts_test",
        size = "small",
        srcs = ["other_package_test.ts"],
        declaration = True,
        main = "other_package_test.js",
        package_json = "//:package_json",
        runner = "node",
        tsconfig = "tsconfig.json",
        deps = modules + [
            "//:node_modules/@bufbuild/protobuf",
            "//:node_modules/@types/node",
        ],
    )
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_cs_test",
            ":" + name + "_py_srcs_private_test",
            ":" + name + "_py_test",
            ":" + name + "_ts_test",
        ],
    )
