"""Module extension for tools/bazelrc."""

load("//tools/bazelisk:release.bzl", "bazel_release")
load(":repos.bzl", "bazel_version_repo")

visibility("private")

def _bazel_version_impl(mctx):
    pin = mctx.read(Label("//:.bazelversion"))
    bazel_version_repo(name = "dx_bazel_version", version = bazel_release(pin).base, pin = pin.strip())
    return mctx.extension_metadata(reproducible = True)

bazel_version = module_extension(
    implementation = _bazel_version_impl,
    doc = "Creates @dx_bazel_version with the official Bazel version .bazelversion builds on and its full pin as a rustc env file.",
)
