"""Analysis test for the protoc that grpc's cc_grpc_library code generation runs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@grpc//bazel:generate_cc.bzl", "generate_cc")
load("//core:platform_analysistest.bzl", "platform_actions_test")

visibility("private")

def _downloaded_protoc_impl(env, actions):
    runs = [action for action in actions if action.argv]
    asserts.equals(env, 1, len(runs), "generate_cc must run protoc once")
    protoc = [f for f in runs[0].inputs.to_list() if f.path == runs[0].argv[0]]
    asserts.equals(env, 1, len(protoc), "the protoc generate_cc runs must be an input of its action")
    asserts.true(env, protoc[0].is_source, "generate_cc must run the downloaded protoc of the resolved proto toolchain, not one built from source: " + str(protoc[0].owner))

_downloaded_protoc_test = platform_actions_test(_downloaded_protoc_impl)

def grpc_protoc_tests(name, proto):
    """Asserts grpc's C++ code generation for proto runs the downloaded protoc of the resolved proto toolchain."""
    generate_cc(
        name = name + "_codegen",
        testonly = True,
        srcs = [proto],
        plugin = "@grpc//src/compiler:grpc_cpp_plugin",
        well_known_protos = False,
        tags = ["manual"],
    )
    _downloaded_protoc_test(name = name, size = "small", target_under_test = name + "_codegen")
