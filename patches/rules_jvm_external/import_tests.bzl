"""Analysis test for the jars that one imported Maven artifact gives."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")

visibility("private")

def _stamps_only_the_compile_jar_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    actions = analysistest.target_actions(env)
    jars = target[JavaInfo].java_outputs[0]
    asserts.equals(env, ["CreateCompileJar"], [action.mnemonic for action in actions])
    asserts.equals(env, [jars.compile_jar], actions[0].outputs.to_list())
    labels = [arg for arg in actions[0].argv if arg.startswith("Target-Label:")]
    asserts.equals(env, 1, len(labels))
    asserts.true(env, labels[0].endswith("//:" + target.label.name), "the compile jar names another target: %s" % labels[0])
    asserts.true(env, jars.class_jar in actions[0].inputs.to_list(), "the runtime jar is not the downloaded jar")
    asserts.equals(env, [jars.class_jar], target[DefaultInfo].files.to_list())
    return analysistest.end(env)

stamps_only_the_compile_jar_test = analysistest.make(_stamps_only_the_compile_jar_impl)
