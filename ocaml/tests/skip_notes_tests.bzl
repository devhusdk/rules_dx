"""Tests of the notes for the OCaml files that `dx lint` and `dx typecheck` do not check."""

load("//core/testing:defs.bzl", "skip_notes_test")
load("//ocaml/private/quality:ocaml.bzl", "real_ocaml_lint_aspect", "real_ocaml_typecheck_aspect")

visibility("private")

_FLAGS = {"//config:workspace": "//core/quality/tests/fixtures/consumer_policy:shared_policy"}

_lint_notes_test = skip_notes_test(real_ocaml_lint_aspect, flags = _FLAGS | {"//config:tool_zanuda": "//config:tool_zanuda_default"})
_notes_test = skip_notes_test(real_ocaml_typecheck_aspect, flags = _FLAGS)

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
    _lint_notes_test(
        name = name + "_no_annot",
        notes = ["zanuda on ocaml/tests/fixtures/runtime/shout.ml: skipped, it reads the .cmt and .cmti files, which the target does not write; drop -no-bin-annot from its opts to check them\n"],
        target_under_test = "//ocaml/tests/fixtures/runtime:no_annot",
        **kwargs,
    )
    _lint_notes_test(
        name = name + "_annot",
        target_under_test = "//ocaml/tests/fixtures/runtime:shout",
        **kwargs,
    )
    native.test_suite(name = name, tests = [name + "_ppx", name + "_checked", name + "_no_annot", name + "_annot"])
