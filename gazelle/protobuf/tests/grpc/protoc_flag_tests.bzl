"""Tests that //config:python_grpc_protoc picks the tool that writes the gRPC stubs."""

load("//core/testing:configured_srcs.bzl", "configured_srcs_rule", "exec_srcs")
load("//core/testing:defs.bzl", "starlark_test")
load("//python:defs.bzl", "python_binary")

visibility("private")

_chosen_protoc_srcs = configured_srcs_rule({
    str(Label("//config:python_grpc_protoc")): str(Label(":chosen_protoc")),
})

def protoc_flag_tests(name, target_srcs, exec_tool_srcs):
    """Declares a test that the chosen protoc writes the stubs of target_srcs, and those of exec_tool_srcs in the exec configuration."""
    python_binary(
        name = "chosen_protoc",
        srcs = ["chosen_protoc.py"],
        testonly = False,
    )
    exec_srcs(name = name + "_exec_tool", srcs = [exec_tool_srcs])
    cases = {
        name + "_target_stubs": target_srcs,
        name + "_exec_stubs": ":" + name + "_exec_tool",
    }
    for case, srcs in cases.items():
        _chosen_protoc_srcs(name = case, srcs = [srcs])
    starlark_test(
        name = name,
        mode = "execution",
        file_checks = {":" + case: 'PROTOC = "chosen"' for case in cases},
    )
