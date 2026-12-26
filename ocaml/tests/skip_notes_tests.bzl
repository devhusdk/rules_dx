"""Tests of the notes for the OCaml files that `dx typecheck` does not check."""

load("//core/testing:defs.bzl", "skip_notes_test")
load("//ocaml/private/quality:ocaml.bzl", "real_ocaml_typecheck_aspect")

visibility("private")

_notes_test = skip_notes_test(real_ocaml_typecheck_aspect, flags = {"//config:workspace": "//core/quality/tests/fixtures/consumer_policy:shared_policy"})

def ocaml_skip_notes_tests(name, **kwargs):
    """Declares the tests that unchecked OCaml files are named with a reason and that checked ones give no note."""
    _notes_test(
        name = name + "_ppx",
        notes = ["ocaml on ocaml/tests/fixtures/runtime/rewritten.ml: skipped, the check cannot run the ppx rewriter //ocaml/tests/fixtures/runtime:rewriter; move code that does not need it to a module without ppx\n"],
        target_under_test = "//ocaml/tests/fixtures/runtime:rewritten",
        **kwargs,
    )
    _notes_test(
        name = name + "_checked",
        target_under_test = "//ocaml/tests/fixtures/runtime:shout",
        **kwargs,
    )
    native.test_suite(name = name, tests = [name + "_ppx", name + "_checked"])
