"""The checks on reading generated BUILD text back into calls."""

load("//core/private/testing:build_text.bzl", "build_strings", "build_targets", "parse_build")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")

_TEXT = """load("@bazel_skylib//rules:native_binary.bzl", "native_binary")

# a comment
package(default_visibility = ["//visibility:public"])

alias(
    name = "dx",
    actual = select({
        ":linux_x86_64": ":dx_linux_x86_64",
        "//conditions:default": ":unsupported",
    }, no_match_error = "say \\"no\\""),
)

config_setting(
    name = "linux_x86_64",
    constraint_values = [
        "@platforms//os:linux",
        "@platforms//cpu:x86_64",
    ],
)

native_binary(name = "dx_linux_x86_64", src = "@dx//file:dx", out = "linux_x86_64/dx", testonly = True, size = 3, tags = None)
"""

def _select(branches, **kwargs):
    return struct(args = [branches], kind = "select", kwargs = kwargs)

def _checks():
    targets = build_targets(_TEXT)
    malformed = {
        "a missing comma": 'alias(name = "a" actual = "b")',
        "a missing comma in a list": 'filegroup(name = "a", srcs = ["b" "c"])',
        "a leading comma": 'filegroup(name = "a", srcs = [, "b"])',
        "an unclosed call": 'alias(name = "a",',
        "an unmatched bracket": 'alias(name = "a"])',
        "a variable": "alias(name = NAME)",
        "a concatenation without a right operand": 'filegroup(name = "a", srcs = ["b"] +)',
        "a concatenation of top-level calls": 'alias(name = "a") + alias(name = "b")',
        "an unterminated string": 'alias(name = "a)',
        "a dict key without a colon": 'alias(name = "a", actual = select({"b" "c"}))',
        "a dict key that is not a string": 'alias(name = "a", actual = select({1: "c"}))',
        "a dict ending after a key": 'alias(name = "a", actual = select({"b": }))',
        "a repeated keyword": 'alias(name = "a", name = "b")',
        "a positional argument after a keyword": 'alias(name = "a", "b")',
        "a keyword without a value": "alias(name = )",
        "a top-level string": '"a"',
        "a top-level comma": 'alias(name = "a"), alias(name = "b")',
    }
    return [
        expect_equal("the calls keep their kinds in order", [call.kind for call in parse_build(_TEXT).calls], ["load", "package", "alias", "config_setting", "native_binary"]),
        expect_equal("a load keeps its positional arguments", parse_build(_TEXT).calls[0].args, ["@bazel_skylib//rules:native_binary.bzl", "native_binary"]),
        expect_equal("targets are keyed by name", sorted(targets.keys()), ["dx", "dx_linux_x86_64", "linux_x86_64"]),
        expect_equal(
            "a select keeps its branches and keyword arguments",
            targets["dx"].kwargs["actual"],
            _select({":linux_x86_64": ":dx_linux_x86_64", "//conditions:default": ":unsupported"}, no_match_error = 'say "no"'),
        ),
        expect_equal("a list keeps its items", targets["linux_x86_64"].kwargs["constraint_values"], ["@platforms//os:linux", "@platforms//cpu:x86_64"]),
        expect_equal(
            "constants and ints decode",
            {key: targets["dx_linux_x86_64"].kwargs[key] for key in ["size", "tags", "testonly"]},
            {"size": 3, "tags": None, "testonly": True},
        ),
        expect_equal(
            "a concatenation keeps its operands in order",
            build_targets('filegroup(name = "a", srcs = ["b"] + glob(["c/**"], allow_empty = True) + select({"//d": ["e"]}))')["a"].kwargs["srcs"],
            struct(args = [["b"], struct(args = [["c/**"]], kind = "glob", kwargs = {"allow_empty": True}), _select({"//d": ["e"]})], kind = "+", kwargs = {}),
        ),
        expect_equal("a concatenation inside a list is one item", build_targets('filegroup(name = "a", srcs = [["b"] + ["c"], "d"])')["a"].kwargs["srcs"], [struct(args = [["b"], ["c"]], kind = "+", kwargs = {}), "d"]),
        expect_equal("strings are reached through a concatenation", build_strings('filegroup(name = "a", srcs = ["b"] + glob(["c"]))'), ["a", "b", "c"]),
        expect_equal("empty text has no calls", parse_build(""), struct(calls = [], error = "")),
        expect_equal("every string is reached through selects and lists", sorted([s for s in build_strings(_TEXT) if s.startswith("@platforms//")]), ["@platforms//cpu:x86_64", "@platforms//os:linux"]),
        expect_equal("select branch keys are strings too", ":linux_x86_64" in build_strings(_TEXT), True),
        expect_equal(
            "malformed text is an error with no calls",
            [case for case, text in malformed.items() if parse_build(text).calls or not parse_build(text).error],
            [],
        ),
    ]

def build_text_tests(name):
    """Declares the test that runs the BUILD text reader checks."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _checks(),
        size = "small",
    )
