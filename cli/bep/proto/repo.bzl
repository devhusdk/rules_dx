"""Module extension that fetches the build event stream protos of the Bazel release in .bazelversion."""

load("//core:fetch.bzl", "fetch_pinned")
load("//tools/bazelisk:release.bzl", "bazel_release")

visibility("private")

_PATHS = [
    "src/main/java/com/google/devtools/build/lib/buildeventstream/proto/build_event_stream.proto",
    "src/main/java/com/google/devtools/build/lib/packages/metrics/package_load_metrics.proto",
    "src/main/java/com/google/devtools/build/lib/skyframe/serialization/analysis/proto/analysis_cache_service_metadata_status.proto",
]

_BUILD = """load("@protobuf//bazel:proto_library.bzl", "proto_library")

package(default_visibility = ["//visibility:public"])

proto_library(
    name = "package_load_metrics_proto",
    srcs = ["src/main/java/com/google/devtools/build/lib/packages/metrics/package_load_metrics.proto"],
    deps = ["@protobuf//:duration_proto"],
)

proto_library(
    name = "analysis_cache_service_metadata_status_proto",
    srcs = ["src/main/java/com/google/devtools/build/lib/skyframe/serialization/analysis/proto/analysis_cache_service_metadata_status.proto"],
)

proto_library(
    name = "build_event_stream_proto",
    srcs = ["src/main/java/com/google/devtools/build/lib/buildeventstream/proto/build_event_stream.proto"],
    deps = [
        ":analysis_cache_service_metadata_status_proto",
        ":package_load_metrics_proto",
        "@bazel_tools//src/main/protobuf:action_cache_proto",
        "@bazel_tools//src/main/protobuf:command_line_proto",
        "@bazel_tools//src/main/protobuf:failure_details_proto",
        "@bazel_tools//src/main/protobuf:invocation_policy_proto",
        "@protobuf//:any_proto",
        "@protobuf//:duration_proto",
        "@protobuf//:timestamp_proto",
    ],
)
"""

def _build_event_stream_repo_impl(rctx):
    for path, sha256 in rctx.attr.files.items():
        fetch_pinned(rctx, ["{}/{}".format(rctx.attr.base_url, path)], sha256 = sha256, download_as = path)
    for patch in rctx.attr.patches:
        rctx.patch(patch, strip = 1)
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

_build_event_stream_repo = repository_rule(
    implementation = _build_event_stream_repo_impl,
    attrs = {
        "base_url": attr.string(mandatory = True),
        "files": attr.string_dict(mandatory = True),
        "patches": attr.label_list(allow_files = [".patch"]),
    },
)

def _build_event_stream_impl(mctx):
    pin = mctx.read(Label("//:.bazelversion")).strip()
    release = bazel_release(pin)
    base_url = "https://raw.githubusercontent.com/{}/bazel/{}".format(release.fork, release.version)
    files = mctx.facts.get(pin)
    if not files or sorted(files) != sorted(_PATHS):
        files = {
            path: mctx.download(url = "{}/{}".format(base_url, path), output = path).sha256
            for path in _PATHS
        }
    _build_event_stream_repo(
        name = "bazel_build_event_stream",
        base_url = base_url,
        files = files,
        patches = [Label("//cli/bep/proto:patches/metadata_status_proto3.patch")],
    )
    return mctx.extension_metadata(reproducible = True, facts = {pin: files})

build_event_stream = module_extension(
    implementation = _build_event_stream_impl,
    doc = "Creates the build event stream protos of the pinned Bazel release.",
)
