"""Tests that one typecheck bundle of Java, Kotlin and Scala checks a target of each language."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/quality:real_core.bzl", "real_make_bundle_aspect")
load("//core/testing:defs.bzl", "output_group_contents", "target_test")
load("//java/private/quality:jvm.bzl", _JVM_MEMBER = "MEMBER")
load("//kotlin/private/quality:kotlin.bzl", _KOTLIN_MEMBER = "MEMBER")
load("//scala/private/quality:scala.bzl", _SCALA_MEMBER = "MEMBER")
load(":request_args.bzl", "quality_requests")

visibility("private")

_BUNDLE = real_make_bundle_aspect("typecheck", [_JVM_MEMBER, _KOTLIN_MEMBER, _SCALA_MEMBER])

def _check(env, target):
    tools = {stage["tool"]: None for request in quality_requests(target.actions) for stage in request.doc.get("stages", [])}
    asserts.equals(env, env.ctx.attr.checked, sorted(tools))
    skipped = [note.partition(" on ")[0] for note in output_group_contents(target, "dx_skips")]
    asserts.equals(env, env.ctx.attr.skipped, sorted(skipped))

_bundle_test = target_test(
    _check,
    attrs = {
        "checked": attr.string_list(doc = "The compilers that check the target."),
        "skipped": attr.string_list(doc = "The compilers that leave files of the target unchecked and say so."),
    },
    extra_target_under_test_aspects = [_BUNDLE],
)

_CASES = {
    "java": struct(target = "//java/tests/fixtures/hello:hello_lib", checked = ["javac"], skipped = []),
    "kotlin": struct(target = "//kotlin/tests/fixtures/hello:hello_lib", checked = ["kotlinc"], skipped = []),
    "kotlin_java": struct(target = "//kotlin/tests/fixtures/hello:mixed_lib", checked = ["kotlinc"], skipped = ["javac"]),
    "kotlin_processor": struct(target = "//kotlin/tests/fixtures/hello:processor_lib", checked = [], skipped = ["kotlinc"]),
    "scala": struct(target = "//scala/tests/fixtures/hello:hello_lib", checked = ["scalac"], skipped = []),
    "scala_java": struct(target = "//scala/tests/fixtures/hello:mixed_lib", checked = ["scalac"], skipped = ["javac"]),
    "scala_unexpanded": struct(target = "//scala/tests/fixtures/hello:unexpanded_lib", checked = [], skipped = ["scalac"]),
}

def jvm_typecheck_tests(name, **kwargs):
    """Declares one test per kind of JVM target that the bundle runs its compiler and names what it leaves out."""
    for case, want in _CASES.items():
        _bundle_test(
            name = name + "_" + case,
            checked = want.checked,
            skipped = want.skipped,
            target_under_test = want.target,
            **kwargs,
        )
    native.test_suite(name = name, tests = [name + "_" + case for case in _CASES])
