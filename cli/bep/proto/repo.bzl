"""The build event stream protos from the pinned Bazel source."""

_COMMIT = "2081482a32a497d35e43fd25e0d8e68cca4db29d"

_FILES = {
    "src/main/java/com/google/devtools/build/lib/buildeventstream/proto/build_event_stream.proto": "f15a652c9804e09fabf3a77919ecaf314750e547daabc7572fd0fad058174316",
    "src/main/java/com/google/devtools/build/lib/packages/metrics/package_load_metrics.proto": "679135cd318b1e13b920ded15094dc80a3483bb0c34514daeaa098b5fe334375",
}

_BUILD = """load("@rules_proto//proto:defs.bzl", "proto_library")

package(default_visibility = ["//visibility:public"])

proto_library(
    name = "package_load_metrics_proto",
    srcs = ["src/main/java/com/google/devtools/build/lib/packages/metrics/package_load_metrics.proto"],
    deps = ["@protobuf//:duration_proto"],
)

proto_library(
    name = "build_event_stream_proto",
    srcs = ["src/main/java/com/google/devtools/build/lib/buildeventstream/proto/build_event_stream.proto"],
    deps = [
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
    for path, sha256 in _FILES.items():
        rctx.download(
            url = "https://raw.githubusercontent.com/devhusdk/bazel/{}/{}".format(_COMMIT, path),
            output = path,
            sha256 = sha256,
        )
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

build_event_stream_repo = repository_rule(
    implementation = _build_event_stream_repo_impl,
    doc = "Fetch the build event stream protos of the Bazel release in .bazelversion.",
)
