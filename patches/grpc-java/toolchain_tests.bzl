"""Analysis tests for the protoc and plugin that grpc-java's patched proto_lang_toolchains run."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@protobuf//bazel/common:proto_lang_toolchain_info.bzl", "ProtoLangToolchainInfo")
load("//core:platform_analysistest.bzl", "platform_target_test")

visibility("private")

def _prebuilt_tools_impl(env, target):
    info = target[ProtoLangToolchainInfo]
    asserts.equals(env, env.ctx.attr._plugin[DefaultInfo].files_to_run.executable, info.plugin.executable)
    asserts.true(env, info.proto_compiler.executable.is_source, "protoc must be the downloaded release binary, not one built from source: " + str(info.proto_compiler.executable.owner))

_prebuilt_tools_test = platform_target_test(
    _prebuilt_tools_impl,
    attrs = {
        "_plugin": attr.label(default = "//java/private/grpc:protoc_gen_grpc_java", cfg = "exec", executable = True),
    },
)

def grpc_java_toolchain_tests(name, toolchains):
    """Asserts each grpc-java proto_lang_toolchain runs the prebuilt protoc-gen-grpc-java and a downloaded protoc."""
    for toolchain in toolchains:
        _prebuilt_tools_test(name = "{}_{}".format(name, Label(toolchain).name), size = "small", target_under_test = toolchain)
    native.test_suite(name = name, tests = ["{}_{}".format(name, Label(toolchain).name) for toolchain in toolchains])
