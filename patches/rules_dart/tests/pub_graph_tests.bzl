"""Tests that walking a pub package's dependency graph fetches each level of it together."""

load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load("@rules_dart//dart/pub:pub_graph.bzl", "PUBSPEC_DEPENDENCIES", "dependency_graph", "fetch_pubspec_dependencies")

visibility("private")

_DEPENDENCIES = {
    "app": ["left", "right"],
    "left": ["shared", "declared"],
    "right": ["shared", "app"],
    "shared": ["last"],
    "last": [],
}

def _dependency_graph_levels_test_impl(ctx):
    env = unittest.begin(ctx)
    fetched = []

    def dependencies(package):
        asserts.true(env, package in [p for level in fetched for p in level], "%s is read before it is fetched" % package)
        return _DEPENDENCIES[package]

    graph = dependency_graph("app", dependencies, follow = _DEPENDENCIES, fetch = fetched.append)

    asserts.equals(env, [["app"], ["left", "right"], ["shared"], ["last"]], fetched)
    asserts.equals(env, _DEPENDENCIES, graph)
    asserts.equals(env, graph, dependency_graph("app", _DEPENDENCIES.get, follow = _DEPENDENCIES))
    return unittest.end(env)

dependency_graph_levels_test = unittest.make(_dependency_graph_levels_test_impl)

def _fetch_pubspec_dependencies_test_impl(ctx):
    env = unittest.begin(ctx)
    calls = []
    repository_ctx = struct(watch = lambda *labels: calls.append(labels))
    left = Label("@rules_dart//:left")
    right = Label("@rules_dart//:right")

    fetch_pubspec_dependencies(repository_ctx, [left])
    asserts.equals(env, [], calls)

    fetch_pubspec_dependencies(repository_ctx, [left, right])
    asserts.equals(env, [(
        left.same_package_label(PUBSPEC_DEPENDENCIES),
        right.same_package_label(PUBSPEC_DEPENDENCIES),
    )], calls)
    return unittest.end(env)

fetch_pubspec_dependencies_test = unittest.make(_fetch_pubspec_dependencies_test_impl)
