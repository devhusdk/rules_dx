"""Tests that protobuf_library declares check targets that run the tools of its sources."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("//core/testing:check_targets.bzl", "check_results_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load("//protobuf:defs.bzl", "protobuf_library")
load("//tools/testing/conformance:defs.bzl", "dx_typecheck_error_test")

visibility(["//protobuf/tests/fixtures/checks"])

_SHARDS = {"format": ["protobuf"], "lint": ["protobuf", "text"], "typecheck": ["protobuf"]}

def _sources_impl(env, target):
    asserts.equals(env, env.ctx.attr.sources, sorted([f.basename for f in target[ProtoInfo].transitive_sources.to_list()]))

_sources_test = target_test(_sources_impl, attrs = {"sources": attr.string_list(doc = "The sources of the target and its deps.")})

def protobuf_checks_tests(name):
    """Declares libraries and tests the ProtoInfo and the check targets that they give."""
    library = name + "_proto"
    protobuf_library(name = library, srcs = ["v1/greet.proto"], tags = ["requires-network"])
    protobuf_library(name = name + "_user_proto", srcs = ["v1/user.proto"], deps = [":" + library])
    protobuf_library(name = name + "_no_lint_proto", srcs = ["v1/greet.proto"], tags = ["negative-fixture", "no-lint"])
    protobuf_library(name = name + "_typecheck_dirty_proto", srcs = ["v1/typecheck_dirty.proto"], tags = ["manual"])

    tests = []
    for owner in [library, name + "_user_proto"]:
        tests += check_results_tests(name = owner, families = _SHARDS)
    tests.append(name + "_sources")
    _sources_test(
        name = tests[-1],
        size = "small",
        sources = ["greet.proto", "user.proto"],
        target_under_test = ":" + name + "_user_proto",
    )
    tests.append(name + "_typecheck_error")
    dx_typecheck_error_test(
        name = tests[-1],
        lang = "protobuf",
        line = 6,
        rule = "COMPILE",
        source = "v1/typecheck_dirty.proto",
        target = ":" + name + "_typecheck_dirty_proto.typecheck",
    )
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        mode = "load",
        checks = [
            expect_equal("a no-lint library has the other check targets", declared_check_kinds(name + "_no_lint_proto"), ["format", "typecheck"]),
            expect_equal("a check target copies the tags of its owner", "requires-network" in native.existing_rule(library + ".lint")["tags"], True),
        ],
    )
    native.test_suite(name = name, tests = tests)
