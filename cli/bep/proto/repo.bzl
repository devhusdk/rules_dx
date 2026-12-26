"""Module extension that fetches the build event stream protos of the Bazel release in .bazelversion."""

load("//core:fetch_files.bzl", "fetch_files")
load("//tools/bazelisk:release.bzl", "bazel_source_pins")

visibility("private")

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
    fetch_files(rctx, [
        struct(canonical_id = " ".join(pin["urls"]), path = path, sha256 = pin["sha256"], urls = pin["urls"])
        for path, pin in json.decode(rctx.attr.files).items()
    ])
    for patch in rctx.attr.patches:
        rctx.patch(patch, strip = 1)
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

_build_event_stream_repo = repository_rule(
    implementation = _build_event_stream_repo_impl,
    attrs = {
        "files": attr.string(mandatory = True),
        "patches": attr.label_list(allow_files = [".patch"]),
    },
)

def _build_event_stream_impl(mctx):
    pins = json.decode(mctx.read(Label("//cli/bep/proto:pins.json")))
    _build_event_stream_repo(
        name = "bazel_build_event_stream",
        files = json.encode(bazel_source_pins(mctx.read(Label("//:.bazelversion")), pins["archives"])),
        patches = [Label("//cli/bep/proto:patches/metadata_status_proto3.patch")],
    )
    return mctx.extension_metadata(reproducible = True)

build_event_stream = module_extension(
    implementation = _build_event_stream_impl,
    doc = "Creates the build event stream protos of the pinned Bazel release.",
)
