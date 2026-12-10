"""Module extension that fetches the stardoc output proto at the pinned build tool version."""

load("//tools/bazelisk:release.bzl", "bazel_release")

_BUILD = """load("@protobuf//bazel:proto_library.bzl", "proto_library")

proto_library(
    name = "stardoc_output_proto",
    srcs = ["stardoc_output.proto"],
    visibility = ["//visibility:public"],
)
"""

def _stardoc_output_proto_repo_impl(rctx):
    rctx.download(
        url = rctx.attr.url,
        output = "stardoc_output.proto",
        sha256 = rctx.attr.sha256,
    )
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

_stardoc_output_proto_repo = repository_rule(
    implementation = _stardoc_output_proto_repo_impl,
    attrs = {
        "sha256": attr.string(mandatory = True),
        "url": attr.string(mandatory = True),
    },
)

def _stardoc_output_proto_impl(mctx):
    pin = mctx.read(Label("//:.bazelversion")).strip()
    release = bazel_release(pin)
    url = "https://raw.githubusercontent.com/{}/bazel/{}/src/main/protobuf/stardoc_output.proto".format(release.fork, release.version)
    sha256 = mctx.facts.get(pin)
    if not sha256:
        sha256 = mctx.download(url = url, output = "stardoc_output.proto").sha256
    _stardoc_output_proto_repo(name = "stardoc_output_proto_src", sha256 = sha256, url = url)
    return mctx.extension_metadata(reproducible = True, facts = {pin: sha256})

stardoc_output_proto = module_extension(
    implementation = _stardoc_output_proto_impl,
    doc = "Creates the stardoc output proto of the pinned build tool.",
)
