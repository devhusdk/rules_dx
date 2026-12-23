"""Wrapper conformance tests for Perl."""

load("//core:conformance.bzl", "dx_wrapper_contract_tests")

visibility("private")

def perl_wrapper_contract_tests(name):
    """Declares the Perl wrapper contract tests."""
    dx_wrapper_contract_tests(
        name = name,
        size = "small",
        file_classes = ["perl"],
    )
