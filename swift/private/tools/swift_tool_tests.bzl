"""Analysis test that swift-format is a link into the Swift toolchain archive, not a copy."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

def _impl(ctx):
    env = analysistest.begin(ctx)
    program = analysistest.target_under_test(env)[DefaultInfo].files_to_run.executable
    writers = [a for a in analysistest.target_actions(env) if program in a.outputs.to_list()]
    asserts.equals(env, ["ExecutableSymlink"], [a.mnemonic for a in writers], "actions writing " + program.short_path)
    for action in writers:
        asserts.equals(env, ["external/"], [f.path[:len("external/")] for f in action.inputs.to_list()], "link target")
    return analysistest.end(env)

swift_format_link_test = analysistest.make(_impl)
