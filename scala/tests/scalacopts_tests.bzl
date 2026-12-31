"""Tests that a target can set the scalac options dx adds, in each spelling scalac takes for the same option."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//core/testing:defs.bzl", "starlark_test")
load("//scala:defs.bzl", "scala_library")
load("//scala/private/toolchain:releases.bzl", "version_suffix")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")
load(":scalac_check_tests.bzl", "SCALAC_CHECK_CLEAN", "scalac_check_log")

visibility("private")

_CLEAN_SOURCE = ["object Clean { def one: Int = 1 }", ""]
_DEPRECATED_SOURCE = [
    "object Deprecated {",
    "  @deprecated(\"use one\", \"1\") def old: Int = 1",
    "  def one: Int = old",
    "}",
    "",
]
_TAGS = ["manual", "negative-fixture", "no-lint", "no-typecheck"]

# Why: the oldest Scala 3 rejects a repeated option, and the newest only another value or a deprecated alias.
_VERSIONS = ["2.13.18", "3.3.9", "3.10.0"]

_SILENCED = ["-Wconf:cat=deprecation:s"]

_CLEAN = {
    "aliases": ["--deprecation", "--feature", "-Xfatal-warnings"],
    "alias_after": ["-deprecation", "--deprecation"],
    "alias_before": ["--feature", "-feature"],
    "alias_other_value": ["-deprecation:false", "--deprecation"],
    "alias_twice": ["--deprecation", "--deprecation"],
    "other_values": ["-deprecation:false", "-feature:false"],
    "repeats": ["-deprecation", "-feature", "-Werror"],
    "repeats_select": select({"//conditions:default": ["-deprecation", "--feature", "-Werror"]}),
    "unused_kind": ["-Wunused:imports"],
}

_RELAXED = {
    "after_alias": ["--deprecation", "-Werror:false"],
    "after_double_dash": ["--unchecked"] + _SILENCED,
    "after_double_dash_select": select({"//conditions:default": ["--unchecked"] + _SILENCED}),
    "after_alias_select": select({"//conditions:default": ["--deprecation"] + _SILENCED}),
    "no_warnings": ["--no-warnings"],
    "value": ["-Werror:false"],
}

_FAILING = {
    "alias": ["-Xfatal-warnings"],
    "default": [],
    "repeat": ["-deprecation"],
    "select": select({"//conditions:default": ["--unchecked"]}),
    "unrelated": ["-unchecked"],
}

def scala_scalacopts_tests(name):
    """Builds and typechecks a clean source with each of _CLEAN, builds a source that uses a deprecated method with each of _RELAXED, and checks that it fails with each of _FAILING."""
    write_file(name = name + "_clean_source", out = name + "_sources/Clean.scala", content = _CLEAN_SOURCE)
    write_file(name = name + "_deprecated_source", out = name + "_sources/Deprecated.scala", content = _DEPRECATED_SOURCE)
    builds = []
    failures = {}
    logs = {}
    for version in _VERSIONS:
        for prefix, src, cases in [
            ("clean", "clean", _CLEAN),
            ("relaxed", "deprecated", _RELAXED),
            ("failing", "deprecated", _FAILING),
        ]:
            for case, scalacopts in cases.items():
                target = "%s_%s_%s%s" % (name, prefix, case, version_suffix(version))
                scala_library(
                    name = target,
                    srcs = [":%s_%s_source" % (name, src)],
                    scala_version = version,
                    scalacopts = scalacopts,
                    tags = _TAGS,
                )
                if prefix == "failing":
                    failures[":" + target] = ("Scalac", "is deprecated")
                    continue
                builds.append(":" + target)
                if prefix == "clean":
                    scalac_check_log(name = target + "_log", target = ":" + target, testonly = True)
                    logs[":" + target + "_log"] = SCALAC_CHECK_CLEAN
    build_test(
        name = name + "_build_test",
        size = "small",
        targets = builds,
    )
    compile_failures_test(
        name = name + "_fail_test",
        cases = failures,
    )
    starlark_test(
        name = name + "_check_test",
        size = "small",
        testonly = True,
        file_checks = logs,
        mode = "execution",
    )
