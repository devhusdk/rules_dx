"""Tests that a newer glibc than the prebuilt runtimes' takes them for all but the start files and glibc libraries."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

RuntimeReposInfo = provider(
    doc = "Repositories that the files of each runtime come from.",
    fields = {"repos": "Dict of a runtime's name to the sorted repository names of its files."},
)

def _runtime_repos_impl(ctx):
    return [RuntimeReposInfo(repos = {
        runtime.label.name.removeprefix("newer_glibc_"): sorted({file.owner.repo_name: None for file in runtime[DefaultInfo].files.to_list()}.keys())
        for runtime in ctx.attr.runtimes
    })]

runtime_repos = rule(
    implementation = _runtime_repos_impl,
    doc = "Reports the repositories of each runtime's files.",
    attrs = {"runtimes": attr.label_list(doc = "Runtimes to report.", mandatory = True)},
)

def _newer_glibc_test_impl(env, target):
    repos = target[RuntimeReposInfo].repos
    prebuilt = {name: any(["llvm_prebuilt_runtimes_" in repo for repo in found]) for name, found in repos.items()}
    asserts.equals(env, {
        "builtins": True,
        "libcxx": True,
        "libraries": False,
        "scrt1": False,
    }, prebuilt, repr(repos))

newer_glibc_test = target_test(_newer_glibc_test_impl)
