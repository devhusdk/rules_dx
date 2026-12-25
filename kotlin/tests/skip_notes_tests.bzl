"""Tests of the notes for the Kotlin and Java files of a target that no compiler check reads."""

load("//core/testing:defs.bzl", "skip_notes_test")
load("//java/private/quality:jvm.bzl", "real_jvm_typecheck_aspect")
load("//kotlin/private/quality:kotlin.bzl", "real_kotlin_typecheck_aspect")

visibility("private")

_kotlinc_notes_test = skip_notes_test(real_kotlin_typecheck_aspect)
_javac_notes_test = skip_notes_test(real_jvm_typecheck_aspect)

def kotlin_skip_notes_tests(name, **kwargs):
    """Declares the tests that a skipped kotlinc check names its cause and that Java files which the target's own build compiles give no note."""
    _kotlinc_notes_test(
        name = name + "_kotlinc",
        notes = ["kotlinc on kotlin/tests/fixtures/hello/Hello.kt: skipped, the check cannot run the annotation processor //kotlin/tests/fixtures/hello:processor; move sources that do not need it to a target without it\n"],
        target_under_test = "//kotlin/tests/fixtures/hello:processor_lib",
        **kwargs,
    )
    _javac_notes_test(
        name = name + "_javac",
        target_under_test = "//kotlin/tests/fixtures/hello:mixed_lib",
        **kwargs,
    )
    native.test_suite(name = name, tests = [name + "_kotlinc", name + "_javac"])
