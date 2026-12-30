"""Tests that a compiler warning fails a target unless its attribute allows warnings."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//cc:defs.bzl", "cc_library")
load("//erlang:defs.bzl", "erlang_app")
load("//haskell:defs.bzl", "haskell_library")
load("//java:defs.bzl", "java_library")
load("//ocaml:defs.bzl", "ocaml_module")
load("//rust:defs.bzl", "rust_library")
load("//swift:defs.bzl", "swift_library")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_TAGS = ["manual", "negative-fixture", "no-lint", "no-typecheck"]

def warning_tests(name, cases):
    """Checks each of cases, a dict from target name to (rule, source, suffix of the target that compiles it, mnemonic, message): it fails by default and builds once warnings are allowed."""
    failures = {}
    for case, (rule, src, suffix, mnemonic, message) in cases.items():
        rule(name = case, srcs = [src], tags = _TAGS)
        rule(name = case + "_allowed", srcs = [src], tags = _TAGS, warnings_as_errors = False)
        failures[":" + case + suffix] = (mnemonic, message)
    compile_failures_test(
        name = name + "_fail_test",
        cases = failures,
    )
    build_test(
        name = name + "_allowed_test",
        size = "small",
        targets = [":%s_allowed" % case for case in cases],
    )

_HASKELL_DEPS = ["//haskell/lib:base"]

_RELAXED_CASES = {
    "cc_copts": struct(
        default = ({"srcs": ["cast.cc"]}, "error: use of old-style cast"),
        mnemonic = "CppCompile",
        other = ({"srcs": ["unused.cc"]}, "error: unused variable 'unused'"),
        relaxed = {"srcs": ["cast.cc"]},
        relaxing = {"copts": ["-Wno-old-style-cast"]},
        rule = cc_library,
        suffix = "",
    ),
    "erlang_erlc_opts": struct(
        default = ({"app_version": "1.0.0", "srcs": ["no_spec.erl"]}, "missing specification"),
        mnemonic = "ERLC",
        other = ({"app_version": "1.0.0", "srcs": ["unused_variable.erl"]}, "variable 'Unused' is unused"),
        relaxed = {"app_version": "1.0.0", "srcs": ["relaxed_spec.erl"]},
        relaxing = {"erlc_opts": ["+nowarn_missing_spec"]},
        rule = erlang_app,
        suffix = "_upstream_beam_files",
    ),
    "haskell_ghcopts": struct(
        default = ({"srcs": ["UnusedImport.hs"], "deps": _HASKELL_DEPS}, "[-Wunused-imports"),
        mnemonic = "HaskellBuildLibrary",
        other = ({"srcs": ["UnusedLocal.hs"], "deps": _HASKELL_DEPS}, "[-Wunused-local-binds"),
        relaxed = {"srcs": ["UnusedImport.hs"], "deps": _HASKELL_DEPS},
        relaxing = {"ghcopts": ["-Wno-unused-imports"]},
        rule = haskell_library,
        suffix = "",
    ),
    "java_warnings_as_errors": struct(
        default = ({"srcs": ["EmptyCatch.java"]}, "[EmptyCatch]"),
        mnemonic = "Javac",
        other = ({"srcs": ["IgnoredResult.java"]}, "[ReturnValueIgnored]"),
        relaxed = {"srcs": ["EmptyCatch.java"]},
        relaxing = {"warnings_as_errors": False},
        rule = java_library,
        suffix = "",
    ),
    "ocaml_opts": struct(
        default = ({"src": "unused_argument.ml"}, "unused variable unused"),
        mnemonic = "CompileOCamlModule",
        other = ({"src": "unused_open.ml"}, "unused open Stdlib.List"),
        relaxed = {"src": "unused_argument.ml"},
        relaxing = {"opts": ["-w", "-27"]},
        rule = ocaml_module,
        suffix = "",
    ),
    "rust_rustc_flags": struct(
        default = ({"srcs": ["unused.rs"]}, "error: unused variable: `unused`"),
        mnemonic = "Rustc",
        other = ({"srcs": ["unreachable.rs"]}, "error: unreachable"),
        relaxed = {"srcs": ["unused.rs"]},
        relaxing = {"rustc_flags": ["-Aunused_variables"]},
        rule = rust_library,
        suffix = "",
    ),
    "swift_copts": struct(
        default = ({"srcs": ["DeprecatedCall.swift"]}, "error: 'old()' is deprecated"),
        mnemonic = "SwiftCompile",
        other = ({"srcs": ["UnusedBinding.swift"]}, "error: initialization of immutable value 'unused' was never used"),
        relaxed = {"srcs": ["DeprecatedCall.swift"]},
        relaxing = {"copts": ["-Wwarning", "DeprecatedDeclaration"]},
        rule = swift_library,
        suffix = "",
    ),
}

def relaxed_warning_tests(name):
    """Checks each of _RELAXED_CASES, a dict from target name to a struct of the rule, the relaxing attrs that turn one warning off, the suffix and mnemonic of the action that compiles it, and the attrs of three sources: default has the warning and fails with its message, relaxed has it too and builds with the relaxing attrs, and other has another warning and still fails with them."""
    for case, spec in _RELAXED_CASES.items():
        spec.rule(name = case + "_default", tags = _TAGS, **spec.default[0])
        spec.rule(name = case + "_relaxed", tags = _TAGS, **(spec.relaxed | spec.relaxing))
        spec.rule(name = case + "_other", tags = _TAGS, **(spec.other[0] | spec.relaxing))
        compile_failures_test(
            name = "%s_%s_fail_test" % (name, case),
            cases = {
                ":%s_default%s" % (case, spec.suffix): (spec.mnemonic, spec.default[1]),
                ":%s_other%s" % (case, spec.suffix): (spec.mnemonic, spec.other[1]),
            },
        )
        build_test(
            name = "%s_%s_relaxed_test" % (name, case),
            size = "small",
            targets = [":%s_relaxed" % case],
        )

def printed_warning_test(name):
    """Checks that warnings_as_errors = False keeps the strict Erlang warnings on: the -Werror of the user still finds one."""
    erlang_app(
        name = name + "_app",
        srcs = ["printed_spec.erl"],
        app_version = "1.0.0",
        erlc_opts = ["-Werror"],
        tags = _TAGS,
        warnings_as_errors = False,
    )
    compile_failures_test(
        name = name,
        cases = {":%s_app_upstream_beam_files" % name: ("ERLC", "missing specification")},
    )
