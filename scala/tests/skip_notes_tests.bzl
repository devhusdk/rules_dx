"""Tests of the notes for the Scala and Java files of a target that no compiler check reads."""

load("//core/testing:defs.bzl", "skip_notes_test")
load("//java/private/quality:jvm.bzl", "real_jvm_typecheck_aspect")
load("//scala/private/quality:scala.bzl", "real_scala_typecheck_aspect")

visibility("private")

_scalac_notes_test = skip_notes_test(real_scala_typecheck_aspect)
_javac_notes_test = skip_notes_test(real_jvm_typecheck_aspect)

def scala_skip_notes_tests(name, **kwargs):
    """Declares the tests that a skipped scalac check names its cause and that the Java files of a Scala target are named as not checked by javac."""
    _scalac_notes_test(
        name = name + "_scalac",
        notes = ["scalac on scala/tests/fixtures/hello/Hello.scala: skipped, the check cannot expand the scalac option -Dhello=$(execpath Hello.scala); write its value out\n"],
        target_under_test = "//scala/tests/fixtures/hello:unexpanded_lib",
        **kwargs,
    )
    _javac_notes_test(
        name = name + "_javac",
        notes = ["javac on scala/tests/fixtures/hello/Greeter.java: skipped, the check with Error Prone reads no Java files of a Kotlin or Scala target; move them to a java_library to check them\n"],
        target_under_test = "//scala/tests/fixtures/hello:mixed_lib",
        **kwargs,
    )
    native.test_suite(name = name, tests = [name + "_scalac", name + "_javac"])
