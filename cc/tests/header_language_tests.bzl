"""Analysis tests for where the C/C++ header language aspect runs and what it reports."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("//cc/private:clang_syntax.bzl", "CcHeaderLanguageInfo", "cc_header_language_aspect")

visibility("private")

_SeenInfo = provider(
    doc = "The header language result of every target reached through deps.",
    fields = {"seen": "dict of string to bool or None: label to its cpp value, or None where the header language aspect did not run."},
)

def _seen_impl(target, ctx):
    """Records the header language result of this target and of everything below it."""
    seen = {}
    for dep in getattr(ctx.rule.attr, "deps", []):
        if _SeenInfo in dep:
            seen.update(dep[_SeenInfo].seen)
    seen[str(target.label)] = target[CcHeaderLanguageInfo].cpp if CcHeaderLanguageInfo in target else None
    return [_SeenInfo(seen = seen)]

_seen_aspect = aspect(
    implementation = _seen_impl,
    doc = "Walks deps everywhere and reads the header language result where that aspect ran.",
    attr_aspects = ["deps"],
    required_aspect_providers = [[CcHeaderLanguageInfo]],
)

def _seen(env):
    """Returns the seen dict of the target under test."""
    return analysistest.target_under_test(env)[_SeenInfo].seen

def _lookup(seen, suffix):
    """Returns the one seen value whose label ends with the suffix."""
    matches = [seen[label] for label in seen if label.endswith(suffix)]
    if len(matches) != 1:
        fail("want one label ending in %s, got %s" % (suffix, seen.keys()))
    return matches[0]

def _external_cpp_impl(ctx):
    """Checks that a header-only library whose only dep is external C++ is C++."""
    env = analysistest.begin(ctx)
    seen = _seen(env)
    asserts.equals(env, True, _lookup(seen, "//:gtest"), "the direct external dep is judged by its own .cc files")
    asserts.equals(env, True, _lookup(seen, ":" + ctx.attr.subject), "the header-only library inherits C++ from the external dep")
    return analysistest.end(env)

_external_cpp_test = analysistest.make(
    _external_cpp_impl,
    attrs = {"subject": attr.string()},
    extra_target_under_test_aspects = [cc_header_language_aspect, _seen_aspect],
)

def _stops_at_external_impl(ctx):
    """Checks that the aspect runs on main-repo deps and direct external deps but not below them."""
    env = analysistest.begin(ctx)
    seen = _seen(env)
    asserts.equals(env, False, _lookup(seen, ":" + ctx.attr.local_dep), "the aspect runs on the main-repo dep")
    asserts.equals(env, True, _lookup(seen, "//:gtest_main"), "the aspect runs on the direct external dep")
    asserts.equals(env, None, _lookup(seen, "//:gtest"), "the aspect does not recurse into the external dep's deps")
    return analysistest.end(env)

_stops_at_external_test = analysistest.make(
    _stops_at_external_impl,
    attrs = {"local_dep": attr.string()},
    extra_target_under_test_aspects = [cc_header_language_aspect, _seen_aspect],
)

def _extensionless_cpp_impl(ctx):
    """Checks that an extensionless header makes a library and its header-only dependents C++."""
    env = analysistest.begin(ctx)
    seen = _seen(env)
    asserts.equals(env, True, _lookup(seen, ":" + ctx.attr.dep), "an extensionless header is a C++ header")
    asserts.equals(env, True, _lookup(seen, ":" + ctx.attr.subject), "the header-only library inherits C++ from its dep")
    return analysistest.end(env)

_extensionless_cpp_test = analysistest.make(
    _extensionless_cpp_impl,
    attrs = {"dep": attr.string(), "subject": attr.string()},
    extra_target_under_test_aspects = [cc_header_language_aspect, _seen_aspect],
)

def header_language_analysis_tests(name, **kwargs):
    """Instantiates the header language aspect analysis tests."""
    write_file(
        name = name + "_header",
        out = name + "/plain.h",
        content = ["#pragma once", ""],
        testonly = True,
    )
    cc_library(
        name = name + "_header_only",
        testonly = True,
        hdrs = [":" + name + "_header"],
        deps = ["@googletest//:gtest"],
    )
    _external_cpp_test(
        name = name + "_external_cpp_test",
        target_under_test = ":" + name + "_header_only",
        subject = name + "_header_only",
        **kwargs,
    )
    cc_library(
        name = name + "_local_dep",
        testonly = True,
    )
    cc_library(
        name = name + "_mixed",
        testonly = True,
        deps = [
            ":" + name + "_local_dep",
            "@googletest//:gtest_main",
        ],
    )
    _stops_at_external_test(
        name = name + "_stops_at_external_test",
        target_under_test = ":" + name + "_mixed",
        local_dep = name + "_local_dep",
        **kwargs,
    )
    write_file(
        name = name + "_extensionless_header",
        out = name + "/Widget",
        content = ["#pragma once", ""],
        testonly = True,
    )
    cc_library(
        name = name + "_extensionless",
        testonly = True,
        hdrs = [":" + name + "_extensionless_header"],
    )
    cc_library(
        name = name + "_extensionless_user",
        testonly = True,
        hdrs = [":" + name + "_header"],
        deps = [":" + name + "_extensionless"],
    )
    _extensionless_cpp_test(
        name = name + "_extensionless_cpp_test",
        target_under_test = ":" + name + "_extensionless_user",
        dep = name + "_extensionless",
        subject = name + "_extensionless_user",
        **kwargs,
    )
