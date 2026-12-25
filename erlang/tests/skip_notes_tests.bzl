"""Tests of the notes for the Erlang files that `dx typecheck` does not check."""

load("//core/testing:defs.bzl", "skip_notes_test")
load("//erlang/private/quality:beam.bzl", "real_erlang_typecheck_aspect")

visibility("private")

_FLAGS = {
    "//config:tool_dialyzer": "//config:tool_dialyzer_default",
    "//config:workspace": "//core/quality/tests/fixtures/consumer_policy:shared_policy",
}

_notes_test = skip_notes_test(real_erlang_typecheck_aspect, flags = _FLAGS)

def erlang_skip_notes_tests(name, **kwargs):
    """Declares the tests that unchecked Erlang files are named with a reason and that checked ones give no note."""
    _notes_test(
        name = name + "_bytecode",
        notes = ["dialyzer on erlang/tests/conformance/src/greet.erl: skipped, it checks only the modules of an erlang_app or elixir_app; put the code to check in one\nerlc on erlang/tests/conformance/src/greet.erl: skipped, it checks only the modules of an erlang_app or elixir_app; put the code to check in one\n"],
        target_under_test = "//erlang/tests/conformance:lint_clean",
        **kwargs,
    )
    _notes_test(
        name = name + "_test",
        notes = ["dialyzer on erlang/tests/conformance/test/greet_tests.erl: skipped, it checks only the modules of an erlang_app or elixir_app; put the code to check in one\nerlc on erlang/tests/conformance/test/greet_tests.erl: skipped, it checks only the modules of an erlang_app or elixir_app; put the code to check in one\n"],
        target_under_test = "//erlang/tests/conformance:pass_subject_test",
        **kwargs,
    )
    _notes_test(
        name = name + "_suite",
        notes = ["dialyzer on erlang/tests/fixtures/erlang_app/store/test/kv_store_SUITE.erl: skipped, it checks only the modules of an erlang_app or elixir_app; put the code to check in one\nerlc on erlang/tests/fixtures/erlang_app/store/test/kv_store_SUITE.erl: skipped, it checks only the modules of an erlang_app or elixir_app; put the code to check in one\n"],
        target_under_test = "//erlang/tests/fixtures/erlang_app/store:kv_store_SUITE",
        **kwargs,
    )
    _notes_test(
        name = name + "_app",
        target_under_test = "//erlang/tests/conformance:hello_app",
        **kwargs,
    )
    native.test_suite(name = name, tests = [name + "_bytecode", name + "_test", name + "_suite", name + "_app"])
