"""Tests that a compiler warning fails a target until the flags of the user let it through."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//cc:defs.bzl", "cc_library", "cc_objc_library")
load("//core:platform_key.bzl", "only_on")
load("//csharp:defs.bzl", "csharp_library")
load("//d:defs.bzl", "d_library")
load("//elixir:defs.bzl", "elixir_app")
load("//erlang:defs.bzl", "erlang_app")
load("//fortran:defs.bzl", "fortran_library")
load("//fsharp:defs.bzl", "fsharp_library")
load("//go:defs.bzl", "go_library")
load("//haskell:defs.bzl", "haskell_library")
load("//java:defs.bzl", "java_library")
load("//kotlin:defs.bzl", "kotlin_library")
load("//ocaml:defs.bzl", "ocaml_module")
load("//rust:defs.bzl", "rust_build_script", "rust_library")
load("//scala:defs.bzl", "scala_library")
load("//swift:defs.bzl", "swift_library")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_TAGS = ["manual", "negative-fixture", "no-lint", "no-typecheck"]

_HASKELL_DEPS = ["//haskell/lib:base"]

# Why: the cgo case needs a Unix C toolchain, as cgo on Windows rejects the MSVC ABI (#10816), and the D case writes to /dev/null.
_UNIX = only_on([
    "@platforms//os:linux",
    "@platforms//os:macos",
])

# Why: the Objective-C case needs the Xcode toolchain, which only macOS has.
_MACOS = ["@platforms//os:macos"]

def _scala(version):
    return struct(
        all = {"scalacopts": ["-Werror:false"]},
        default = ({"scala_version": version, "srcs": ["DeprecatedCall.scala"]}, "is deprecated"),
        mnemonic = "Scalac",
        one = {"scalacopts": ["-Wconf:cat=deprecation:s"]},
        other = ({"scala_version": version, "srcs": ["PartialMatch.scala"]}, "match may not be exhaustive"),
        rule = scala_library,
    )

_CASES = {
    "cc": struct(
        all = {"copts": ["-Wno-error"]},
        default = ({"srcs": ["cast.cc"]}, "error: use of old-style cast"),
        mnemonic = "CppCompile",
        one = {"copts": ["-Wno-old-style-cast"]},
        other = ({"srcs": ["unused.cc"]}, "error: unused variable 'unused'"),
        rule = cc_library,
    ),
    "cgo": struct(
        all = {"copts": ["-Wno-error"]},
        compatible = _UNIX,
        default = ({"cgo": True, "importpath": "warnings", "srcs": ["literal.go"]}, "[-Werror,-Wliteral-conversion]"),
        mnemonic = "GoCompilePkg",
        one = {"copts": ["-Wno-literal-conversion"]},
        other = ({"cgo": True, "importpath": "warnings", "srcs": ["directive.go"]}, "careful"),
        rule = go_library,
    ),
    "csharp": struct(
        all = {"treat_warnings_as_errors": False},
        default = ({"srcs": ["UnusedVariable.cs"]}, "error CS0168"),
        mnemonic = "CSharpCompile",
        one = {"nowarn": ["CS0168"]},
        other = ({"srcs": ["UnreadVariable.cs"]}, "error CS0219"),
        rule = csharp_library,
    ),
    "d": struct(
        all = {"dopts": ["-wi"]},
        compatible = _UNIX,
        default = ({"dopts": ["-D", "-Df=/dev/null"], "srcs": ["unknown_param.d"]}, "has no parameter 'nope'"),
        mnemonic = "Dcompile",
        rule = d_library,
    ),
    "elixir": struct(
        all = {"warnings_as_errors": False},
        default = ({"app_version": "1.0.0", "srcs": ["undefined_call.ex"]}, "Missing.Module.run/0 is undefined"),
        mnemonic = "ELIXIRC",
        one = {"no_warn_undefined": ["Missing.Module"]},
        other = ({"app_version": "1.0.0", "srcs": ["unused_variable.ex"]}, "variable \"unused\" is unused"),
        rule = elixir_app,
        suffix = "_upstream_beam_files",
    ),
    "erlang": struct(
        default = ({"app_version": "1.0.0", "srcs": ["no_spec.erl"]}, "missing specification"),
        mnemonic = "ERLC",
        one = {"erlc_opts": ["+nowarn_missing_spec"]},
        other = ({"app_version": "1.0.0", "srcs": ["unused_variable.erl"]}, "variable 'Unused' is unused"),
        relaxed = {"app_version": "1.0.0", "srcs": ["relaxed_spec.erl"]},
        rule = erlang_app,
        suffix = "_upstream_beam_files",
    ),
    "fortran": struct(
        all = {"warnings_as_errors": False},
        default = ({"srcs": ["overflow.f90"]}, "[-Wfolding-exception]"),
        mnemonic = "FortranCompile",
        one = {"copts": ["-Wno-folding-exception"]},
        other = ({"srcs": ["unset_result.f90"]}, "answer"),
        rule = fortran_library,
    ),
    "fsharp": struct(
        all = {"treat_warnings_as_errors": False},
        default = ({"srcs": ["PartialMatch.fs"]}, "error FS0025"),
        mnemonic = "FSharpCompile",
        one = {"nowarn": ["FS0025"]},
        other = ({"srcs": ["IgnoredValue.fs"]}, "error FS0020"),
        rule = fsharp_library,
    ),
    "haskell": struct(
        all = {"ghcopts": ["-Wwarn"]},
        default = ({"deps": _HASKELL_DEPS, "srcs": ["UnusedImport.hs"]}, "[-Wunused-imports"),
        mnemonic = "HaskellBuildLibrary",
        one = {"ghcopts": ["-Wno-unused-imports"]},
        other = ({"deps": _HASKELL_DEPS, "srcs": ["UnusedLocal.hs"]}, "[-Wunused-local-binds"),
        rule = haskell_library,
    ),
    "java": struct(
        all = {"javacopts": ["-Werror:none", "-XepAllErrorsAsWarnings"]},
        default = ({"srcs": ["EmptyCatch.java"]}, "[EmptyCatch]"),
        mnemonic = "Javac",
        one = {"javacopts": ["-Xep:EmptyCatch:OFF"]},
        other = ({"srcs": ["IgnoredResult.java"]}, "[ReturnValueIgnored]"),
        rule = java_library,
    ),
    "kotlin": struct(
        all = {"kotlinc_opts": ":report"},
        default = ({"srcs": ["DeprecatedCall.kt"]}, "is deprecated"),
        mnemonic = "KotlinCompile",
        one = {"kotlinc_opts": ":no_deprecation"},
        other = ({"srcs": ["UncheckedCast.kt"]}, "unchecked cast"),
        rule = kotlin_library,
    ),
    "objc": struct(
        all = {"copts": ["-Wno-error"], "features": ["-treat_warnings_as_errors"]},
        compatible = _MACOS,
        default = ({"copts": ["-fno-objc-arc"], "srcs": ["unused.m"]}, "error: unused variable 'unused'"),
        mnemonic = "ObjcCompile",
        one = {"copts": ["-Wno-unused-variable"]},
        other = ({"copts": ["-fno-objc-arc"], "srcs": ["literal.m"]}, "error: implicit conversion from 'double' to 'int'"),
        rule = cc_objc_library,
    ),
    "ocaml": struct(
        all = {"opts": ["-warn-error", "-a"]},
        default = ({"src": "unused_argument.ml"}, "unused variable unused"),
        mnemonic = "CompileOCamlModule",
        one = {"opts": ["-w", "-27"]},
        other = ({"src": "unused_rec.ml"}, "unused rec flag"),
        rule = ocaml_module,
    ),
    "rust": struct(
        all = {"rustc_flags": ["--warn=warnings"]},
        default = ({"srcs": ["unused.rs"]}, "error: unused variable: `unused`"),
        mnemonic = "Rustc",
        one = {"rustc_flags": ["-Aunused_variables"]},
        other = ({"srcs": ["unreachable.rs"]}, "error: unreachable"),
        rule = rust_library,
    ),
    "rust_script": struct(
        all = {"rustc_flags": ["--warn=warnings"]},
        default = ({"srcs": ["unused_script.rs"]}, "error: unused variable: `unused`"),
        mnemonic = "Rustc",
        one = {"rustc_flags": ["-Aunused_variables"]},
        other = ({"srcs": ["unreachable_script.rs"]}, "error: unreachable"),
        rule = rust_build_script,
        suffix = "_",
    ),
    "scala": _scala("2.13.18"),
    "scala3": _scala("3.3.9"),
    "scala_java": struct(
        all = {"javacopts": ["-Werror:none", "-XepAllErrorsAsWarnings"]},
        default = ({"srcs": ["RawType.java"]}, "[rawtypes]"),
        mnemonic = "Javac",
        one = {"javacopts": ["-Xlint:-rawtypes"]},
        other = ({"srcs": ["RedundantCast.java"]}, "[cast]"),
        rule = scala_library,
    ),
    "swift": struct(
        all = {"copts": ["-no-warnings-as-errors"]},
        default = ({"srcs": ["DeprecatedCall.swift"]}, "error: 'old()' is deprecated"),
        mnemonic = "SwiftCompile",
        one = {"copts": ["-Wwarning", "DeprecatedDeclaration"]},
        other = ({"srcs": ["UnusedBinding.swift"]}, "error: initialization of immutable value 'unused' was never used"),
        rule = swift_library,
    ),
}

def _with(attrs, flags):
    """Returns attrs with flags, whose lists follow the ones of attrs."""
    return attrs | {key: attrs[key] + value if key in attrs else value for key, value in flags.items()}

def warning_tests(name):
    """Checks each of _CASES, a dict from target name to a struct of the rule, the suffix and mnemonic of the action that compiles it, the attrs and message of a default and another warning that each fail the build, the attrs one that let only the default warning through, and the attrs all that let both through. An Erlang module name is unique in a package, so relaxed names another source with the default warning."""
    for case, spec in _CASES.items():
        default, message = spec.default
        other, other_message = getattr(spec, "other", (None, None))
        suffix = getattr(spec, "suffix", "")
        targets = {"default": default}
        failures = {"default": message}
        if hasattr(spec, "one"):
            targets |= {"one": _with(getattr(spec, "relaxed", default), spec.one), "one_other": _with(other, spec.one)}
            failures["one_other"] = other_message
        if hasattr(spec, "all"):
            targets["all"] = _with(default, spec.all)
            if other:
                targets["all_other"] = _with(other, spec.all)
        for target, attrs in targets.items():
            spec.rule(name = "%s_%s" % (case, target), tags = _TAGS, **attrs)
        compatible = getattr(spec, "compatible", [])
        compile_failures_test(
            name = "%s_%s_fail_test" % (name, case),
            cases = {":%s_%s%s" % (case, target, suffix): (spec.mnemonic, text) for target, text in failures.items()},
            target_compatible_with = compatible,
        )
        build_test(
            name = "%s_%s_build_test" % (name, case),
            size = "small",
            target_compatible_with = compatible,
            targets = [":%s_%s" % (case, target) for target in targets if target not in failures],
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
