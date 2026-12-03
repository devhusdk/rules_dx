"""Unit tests for the Scala versions wartremover is pinned for."""

load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load("//scala/private/quality:scalac_check.bzl", "wartremover_attr")

def _impl(ctx):
    env = unittest.begin(ctx)
    asserts.equals(env, "_wartremover_2_13_18", wartremover_attr("2.13.18"))
    asserts.equals(env, "_wartremover_3_3_9", wartremover_attr("3.3.9"))
    asserts.equals(env, None, wartremover_attr("2.13.17"))
    asserts.equals(env, None, wartremover_attr("3.4.0"))
    return unittest.end(env)

_test = unittest.make(_impl)

def wartremover_version_tests(name):
    """Asserts that only the pinned Scala versions resolve a wartremover plugin."""
    _test(name = name)
