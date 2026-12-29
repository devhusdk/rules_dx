"""Tests of the notes for the OCaml files that `dx lint` and `dx typecheck` do not check."""

load("//core/testing:defs.bzl", "skip_notes_test")
load("//ocaml/private/quality:ocaml.bzl", "real_ocaml_lint_aspect", "real_ocaml_typecheck_aspect")

visibility("private")

_FLAGS = {"//config:workspace": "//core/quality/tests/fixtures/consumer_policy:shared_policy"}

_lint_notes_test = skip_notes_test(real_ocaml_lint_aspect, flags = _FLAGS | {"//config:tool_zanuda": "//config:tool_zanuda_default"})
_notes_test = skip_notes_test(real_ocaml_typecheck_aspect, flags = _FLAGS)

_NO_ANNOT = {
    "no_annot": "ocaml/tests/fixtures/runtime/shout.ml",
    "no_annot_own_mli": "ocaml/tests/fixtures/runtime/greet.ml ocaml/tests/fixtures/runtime/greet.mli",
    "no_annot_with_annot_sig": "ocaml/tests/fixtures/runtime/greet.ml",
}

_NO_ZANUDA = "zanuda: skipped, not supported on {}. Reason: no zanuda prebuilt is published for Windows\n"

def ocaml_skip_notes_tests(name, **kwargs):
    """Declares the tests that unchecked OCaml files are named with a reason and that checked ones give no note, except on Windows, which has no zanuda."""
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
    for (target, sources) in _NO_ANNOT.items():
        _lint_notes_test(
            name = name + "_" + target,
            notes = ["zanuda on {}: skipped, it reads the .cmt and .cmti files, which the target does not write; drop -no-bin-annot from its opts to check them\n".format(sources)],
            target_under_test = "//ocaml/tests/fixtures/runtime:" + target,
            **kwargs,
        )
    _lint_notes_test(
        name = name + "_annot",
        notes = select({
            "//core/env:windows_arm64": [_NO_ZANUDA.format("windows_arm64")],
            "//core/env:windows_x86_64": [_NO_ZANUDA.format("windows_x86_64")],
            "//conditions:default": [],
        }),
        target_under_test = "//ocaml/tests/fixtures/runtime:shout",
        **kwargs,
    )
    _lint_notes_test(
        name = name + "_ppx_lint",
        notes = select({
            "//core/env:windows_arm64": [_NO_ZANUDA.format("windows_arm64")],
            "//core/env:windows_x86_64": [_NO_ZANUDA.format("windows_x86_64")],
            "//conditions:default": ["zanuda on ocaml/tests/fixtures/runtime/rewritten.ml: skipped, it cannot tell the code a ppx generates from yours; move code that does not need it to a module without ppx\n"],
        }),
        target_under_test = "//ocaml/tests/fixtures/runtime:rewritten",
        **kwargs,
    )
    native.test_suite(name = name, tests = [name + "_ppx", name + "_ppx_lint", name + "_checked", name + "_annot"] + [name + "_" + target for target in _NO_ANNOT])
