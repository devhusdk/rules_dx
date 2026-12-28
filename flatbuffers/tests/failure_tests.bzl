"""Analysis tests for FlatBuffers include staging."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:stage.bzl", "schema_root")
load("//core/testing:defs.bzl", "actions_test", "target_test")
load("//flatbuffers/private:codegen.bzl", "flatbuffers_cc_aspect")
load("//flatbuffers/private:java.bzl", "flatbuffers_java_aspect")
load("//flatbuffers/private:providers.bzl", "FlatBuffersInfo")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")
load("//tools/testing:path_mapping.bzl", "path_mapped_actions_rule")
load("//tools/testing/conformance:staging.bzl", "undeclared_input_test")

visibility("private")

def _stage_args_impl(env, actions):
    action = [a for a in actions if a.mnemonic == "FlatcRust"][0]
    argv = action.argv
    roots = [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == "-I"]
    asserts.true(env, len(roots) > 0, "no include roots")
    for root in roots:
        asserts.true(env, root.endswith("/_fbs_stage"), "include root: " + root)
    asserts.false(env, "." in argv, "argv has a bare '.'")
    for f in action.inputs.to_list():
        if f.extension == "fbs":
            asserts.true(env, "_fbs_stage/" in f.path, "unstaged input " + f.path)

flatbuffers_stage_args_test = actions_test(_stage_args_impl)

flatbuffers_undeclared_rust_test = undeclared_input_test("FlatcRust", "fbs")

def _chain_stage_impl(env, target):
    info = target[FlatBuffersInfo]
    symlinks = actions_with_mnemonic(env, "Symlink")
    asserts.equals(env, ["c.fbs"], [f.basename for a in symlinks for f in a.outputs.to_list()])
    asserts.equals(env, ["a.fbs", "b.fbs", "c.fbs"], sorted([f.basename for f in info.staged.to_list()]))
    roots = {schema_root(entry): None for entry in info.transitive_imports.to_list()}.keys()
    asserts.equals(env, 1, len(roots))
    asserts.true(env, roots[0].endswith("/flatbuffers/tests/_fbs_stage"), "include root: " + roots[0])
    asserts.equals(env, [], [f.path for f in info.staged.to_list() if not f.path.startswith(roots[0] + "/")])

flatbuffers_chain_stage_test = target_test(_chain_stage_impl)

flatbuffers_cc_path_mapping_test = path_mapped_actions_rule(aspects = [flatbuffers_cc_aspect], attrs = {"gen_object_api": attr.bool(default = False)})

flatbuffers_java_path_mapping_test = path_mapped_actions_rule(aspects = [flatbuffers_java_aspect])
