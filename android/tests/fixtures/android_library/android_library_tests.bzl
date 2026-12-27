"""Analysis tests of JVM libraries that build for Android."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_java//java:defs.bzl", "JavaInfo")
load("//java/tests:jvm_aspects.bzl", "jvm_check_aspect")
load("//kotlin/tests:kotlin_aspects.bzl", "KtJvmInfo", "kotlinc_check_aspect")

visibility("private")

def _providers_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.true(env, JavaInfo in target, "%s has no JavaInfo" % target.label)
    asserts.equals(env, ctx.attr.kotlin, KtJvmInfo in target)
    if JavaInfo in target:
        jars = [jar.basename for jar in target[JavaInfo].runtime_output_jars]
        asserts.true(env, jars, "%s has no runtime output jar" % target.label)
    return analysistest.end(env)

_providers_test = analysistest.make(
    _providers_impl,
    attrs = {
        "kotlin": attr.bool(mandatory = True),
    },
)

def android_library_providers_test(name, library, kotlin, size = "small"):
    """Asserts the Android library `library` of this package returns its JVM providers."""
    _providers_test(
        name = name,
        size = size,
        target_under_test = ":" + library,
        kotlin = kotlin,
    )

_CheckActionsInfo = provider(
    doc = "Actions of the subject's library with the JVM check aspect applied.",
    fields = {"actions": "The library's actions, the check aspect's included."},
)

def _check_subject_impl(ctx):
    return [_CheckActionsInfo(actions = ctx.attr.library[0].actions)]

def _android_impl(_settings, _attr):
    return {"//command_line_option:platforms": [str(Label("//android:arm64-v8a"))]}

_android_transition = transition(
    implementation = _android_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _on_android(check_aspect, compiler):
    return rule(
        implementation = _check_subject_impl,
        doc = "Applies the %s check aspect to the library built for Android." % compiler,
        attrs = {"library": attr.label(mandatory = True, cfg = _android_transition, aspects = [check_aspect])},
    )

_javac_subject = _on_android(jvm_check_aspect, "javac")
_kotlinc_subject = _on_android(kotlinc_check_aspect, "kotlinc")

_SUBJECTS = {"JavacCheck": _javac_subject, "KotlincCheck": _kotlinc_subject}

def _android_jar_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    runs = [a for a in target[_CheckActionsInfo].actions if a.mnemonic == ctx.attr.mnemonic]
    asserts.equals(env, 1, len(runs), "want one %s action" % ctx.attr.mnemonic)
    jars = [f for run in runs for f in run.inputs.to_list() if f.basename == "android.jar"]
    asserts.true(env, jars, "%s has no android.jar input" % ctx.attr.mnemonic)
    return analysistest.end(env)

_android_jar_test = analysistest.make(_android_jar_impl, attrs = {"mnemonic": attr.string(mandatory = True)})

def android_platform_classpath_test(name, library, mnemonic, size = "small"):
    """Asserts the `mnemonic` check of the wrapped `library` gets android.jar when it builds for Android."""
    _SUBJECTS[mnemonic](name = name + "_subject", library = ":" + library + "_upstream", testonly = True)
    _android_jar_test(name = name, size = size, target_under_test = name + "_subject", mnemonic = mnemonic)
