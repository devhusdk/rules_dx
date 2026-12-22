"""Proofs that a build naming a non-default Flutter SDK resolves the toolchain registered for it."""

load("//core/testing:sdk_selection.bzl", "probe_rule", "resolves_test_rule", "unregistered_test_rule")

visibility("private")

probe = probe_rule(str(Label("//flutter/private/toolchain:toolchain_type")))

resolves_test = resolves_test_rule(
    str(Label("//flutter/private/toolchain:sdk")),
    str(Label("//flutter/tests/fixtures/sdk_selection:other_toolchain")),
)

unregistered_test = unregistered_test_rule()
