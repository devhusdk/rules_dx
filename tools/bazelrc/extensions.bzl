"""Module extension for tools/bazelrc."""

load("//tools/bazelisk:release.bzl", "bazel_release")
load(":repos.bzl", "bazel_version_repo")


def _bazel_version_impl(mctx):
    release = bazel_release(mctx.read(Label("//:.bazelversion")))
    bazel_version_repo(name = "dx_bazel_version", version = release.base)
    return mctx.extension_metadata(reproducible = True)


bazel_version = module_extension(
    implementation = _bazel_version_impl,
    doc = "Creates @dx_bazel_version with the official Bazel version .bazelversion builds on as a rustc env file.",
)
