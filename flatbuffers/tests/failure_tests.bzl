"""Analysis tests for FlatBuffers include staging."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//flatbuffers/private:codegen.bzl", "FlatBuffersCcStageInfo", "FlatBuffersJavaStageInfo")
load("//flatbuffers/private:defs.bzl", "FlatBuffersInfo")
load("//tools/testing/conformance:staging.bzl", "stage_info_test", "undeclared_input_test")

def _stage_args_impl(ctx):
    env = analysistest.begin(ctx)
    action = [a for a in analysistest.target_actions(env) if a.mnemonic == "FlatcRust"][0]
    argv = action.argv
    roots = [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == "-I"]
    asserts.true(env, len(roots) > 0, "no include roots")
    for root in roots:
        asserts.true(env, root.endswith("/_fbs_stage"), "include root: " + root)
    asserts.false(env, "." in argv, "argv has a bare '.'")
    for f in action.inputs.to_list():
        if f.extension == "fbs":
            asserts.true(env, "_fbs_stage/" in f.path, "unstaged input " + f.path)
    return analysistest.end(env)

flatbuffers_stage_args_test = analysistest.make(_stage_args_impl)

flatbuffers_undeclared_rust_test = undeclared_input_test("FlatcRust", "fbs")

def _undeclared_java_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[FlatBuffersJavaStageInfo]
    names = [f.basename for f in info.staged.to_list()]
    asserts.true(env, "lost.fbs" in names, "declared schema missing: " + str(names))
    asserts.false(env, "hidden.fbs" in names, "undeclared include is readable: " + str(names))
    return analysistest.end(env)

flatbuffers_undeclared_java_test = analysistest.make(_undeclared_java_impl)

flatbuffers_java_stage_test = stage_info_test(FlatBuffersJavaStageInfo, "/_fbs_stage", "/_fbs_stage/")

flatbuffers_cc_stage_test = stage_info_test(FlatBuffersCcStageInfo, "/_fbs_stage", "_fbs_stage/")

def _chain_stage_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[FlatBuffersInfo]
    symlinks = [a for a in analysistest.target_actions(env) if a.mnemonic == "Symlink"]
    asserts.equals(env, ["c.fbs"], [f.basename for a in symlinks for f in a.outputs.to_list()])
    asserts.equals(env, ["a.fbs", "b.fbs", "c.fbs"], sorted([f.basename for f in info.staged.to_list()]))
    asserts.equals(env, 1, len(info.stage_roots.to_list()))
    return analysistest.end(env)

flatbuffers_chain_stage_test = analysistest.make(_chain_stage_impl)
