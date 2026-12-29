"""Tests that a newer glibc shares every runtime with the default glibc but the start files and glibc libraries."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

RuntimeReposInfo = provider(
    doc = "Repositories that the files of each runtime come from.",
    fields = {"repos": "Dict of a runtime's name to the sorted repository names of its files."},
)

def _runtime_repos_impl(ctx):
    return [RuntimeReposInfo(repos = {
        runtime.label.name: sorted({file.owner.repo_name: None for file in runtime[DefaultInfo].files.to_list()}.keys())
        for runtime in ctx.attr.runtimes
    })]

runtime_repos = rule(
    implementation = _runtime_repos_impl,
    doc = "Reports the repositories of each runtime's files.",
    attrs = {"runtimes": attr.label_list(doc = "Runtimes to report.", mandatory = True)},
)

def _newer_glibc_test_impl(env, target):
    repos = target[RuntimeReposInfo].repos
    for name in ["builtins", "libcxx"]:
        asserts.equals(env, repos["default_glibc_" + name], repos["newer_glibc_" + name], name)
    for name in ["libraries", "scrt1"]:
        found = repos["newer_glibc_" + name]
        asserts.false(env, any(["llvm_prebuilt_runtimes_" in repo for repo in found]), "%s of a newer glibc comes from %s" % (name, found))

newer_glibc_test = target_test(_newer_glibc_test_impl)
