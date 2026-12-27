"""Analysis tests on the Java toolchain rules_dx registers."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_java//java/common:java_common.bzl", "java_common")
load("//core/modules:versions.bzl", "JAVA_MAJOR")
load("//core/testing:defs.bzl", "coverage_subject_settings", "target_test")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

def _multiplex_sandboxing_impl(env, target):
    toolchain = target[java_common.JavaToolchainInfo]
    asserts.true(env, toolchain._javac_supports_multiplex_workers, "JavaBuilder is not a multiplex worker")
    asserts.true(env, toolchain._javac_supports_worker_multiplex_sandboxing, "JavaBuilder cannot multiplex in a sandbox")

java_multiplex_sandboxing_test = target_test(_multiplex_sandboxing_impl)

def _coverage_sandboxing_impl(env, target):
    toolchain = target[java_common.JavaToolchainInfo]
    asserts.true(env, toolchain._javac_supports_worker_multiplex_sandboxing, "an instrumented Javac does not run in a multiplex sandbox")
    asserts.equals(env, Label("//java/private/toolchain:JavaBuilder_deploy"), toolchain._javabuilder.tool.executable.owner, "JavaBuilder reads paths-for-coverage outside the sandbox")

java_coverage_sandboxing_test = target_test(
    _coverage_sandboxing_impl,
    config_settings = coverage_subject_settings(),
)

def _jdk_without_jmods_impl(env, target):
    jmods = [file.path for file in target[DefaultInfo].files.to_list()]
    asserts.equals(env, [], jmods, "the JDK download holds jmods, which no Java toolchain reads")

jdk_without_jmods_test = target_test(_jdk_without_jmods_impl)

def _release_impl(env, target):
    info = target[java_common.JavaToolchainInfo]
    javacopts = info._javacopts_list
    asserts.true(env, "--release" in javacopts, "level 17 compiles without --release, so it accepts newer APIs")
    for file in info._bootclasspath_info._system_inputs.to_list():
        asserts.false(env, "remotejdk17_" in file.owner.repo_name, "%s is from a whole second JDK" % file.path)

java_release_test = target_test(
    _release_impl,
    config_settings = {
        "//command_line_option:java_language_version": "17",
        "//command_line_option:java_runtime_version": "remotejdk_" + JAVA_MAJOR,
    },
)

def _lint_impl(env, _target):
    actions = actions_with_mnemonic(env, "Javac")
    asserts.equals(env, 1, len(actions), "expected one Javac action")
    flags = [flag for flag in ["-Xlint:all", "-Werror"] if flag in actions[0].argv]
    asserts.equals(env, ["-Xlint:all", "-Werror"] if env.ctx.attr.strict else [], flags)

java_lint_test = target_test(_lint_impl, attrs = {"strict": attr.bool(mandatory = True)})

def _patched_jar_runtime_impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, "PatchJar")
    asserts.equals(env, 1, len(actions), "expected one PatchJar action")
    java = actions[0].argv[0]
    asserts.true(env, "remotejdk%s_" % JAVA_MAJOR in java, "PatchJar runs %s, not remotejdk_%s" % (java, JAVA_MAJOR))
    return analysistest.end(env)

# Bazel's default exec JDK is remotejdk_11, which cannot compile for the Java 21 that PatchJar
# targets, so a consumer without the rules_dx bazelrc must still get the pinned runtime.
patched_jar_runtime_test = analysistest.make(
    _patched_jar_runtime_impl,
    config_settings = {"//command_line_option:tool_java_runtime_version": "remotejdk_11"},
)
