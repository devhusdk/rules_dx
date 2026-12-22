"""Analysis tests for protos outside the package of the generating rule."""

load("//core:failure_test.bzl", "failure_test")
load("//csharp:proto.bzl", "csharp_proto_library")
load("//python:grpc.bzl", "python_grpc_library")
load("//typescript/tests:proto_srcs.bzl", "ts_proto_srcs")

def proto_package_tests(name):
    """Instantiates the tests that reject a proto_library from another package."""
    python_grpc_library(
        name = name + "_py",
        proto = "//typescript/tests/fixtures/proto:user_proto",
        py_proto = ":greeter_py_proto",
        tags = ["manual"],
        testonly = True,
    )
    ts_proto_srcs(
        name = name + "_ts_srcs",
        proto = "//typescript/tests/fixtures/proto:user_proto",
        tags = ["manual"],
        testonly = True,
    )
    csharp_proto_library(
        name = name + "_cs",
        proto = "//typescript/tests/fixtures/proto:user_proto",
        tags = ["manual"],
        testonly = True,
    )
    tests = []
    for lang in ["cs", "py", "ts"]:
        failure_test(name = name + "_" + lang + "_test", target = ":" + name + "_" + lang + "_srcs", expected_failure_substring = "must be in the package")
        tests.append(":" + name + "_" + lang + "_test")
    native.test_suite(name = name, tests = tests)
