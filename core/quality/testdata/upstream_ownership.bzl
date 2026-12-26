"""Ownership probes for ordinary upstream native targets."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core/quality/testdata:all_languages.bzl", "upstream_direct_sources")
load("//core/testing:defs.bzl", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility("private")

def _render_ownership(direct_sources):
    """Renders derived ownership as sorted class to basename text."""
    parts = []
    for class_id in sorted(direct_sources.keys()):
        names = sorted([f.basename for f in direct_sources[class_id].to_list()])
        parts.append(class_id + ":" + ",".join(names))
    if len(parts) == 0:
        return "(empty)"
    return ";".join(parts)

def _upstream_ownership_probe_impl(target, ctx):
    """Reports the upstream ownership derivation for one target."""
    (recognized, direct_sources, error) = upstream_direct_sources(target, ctx)
    return [DxSubjectInfo(fields = {
        "error": error if error != "" else "(none)",
        "ownership": _render_ownership(direct_sources),
        "recognized": str(recognized),
    })]

upstream_ownership_probe = aspect(
    implementation = _upstream_ownership_probe_impl,
)

def _upstream_ownership_subject_impl(ctx):
    """Re-exposes the probe observations as subject fields."""
    info = ctx.attr.target[DxSubjectInfo]
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = dict(info.fields)),
    ]

upstream_ownership_subject = rule(
    implementation = _upstream_ownership_subject_impl,
    attrs = {
        "target": attr.label(
            aspects = [upstream_ownership_probe],
            mandatory = True,
        ),
    },
)

def _no_context_cc_impl(_ctx):
    """Provides native compilation info without srcs, hdrs or non_arc_srcs."""
    return [CcInfo(compilation_context = cc_common.create_compilation_context())]

no_context_cc = rule(
    implementation = _no_context_cc_impl,
    attrs = {
        "sources": attr.label_list(allow_files = True, doc = "Sources under an attribute the cc recognizer does not read."),
    },
)

UPSTREAM_OWNERSHIP_OBSERVATIONS = """subject //core/quality/testdata:upstream_cc_configured_subject
field error=(none)
field ownership=c:upstream_hello.h;cpp:upstream_hello.cc
field recognized=True
subject //core/quality/testdata:upstream_cc_empty_subject
field error=(none)
field ownership=(empty)
field recognized=True
subject //core/quality/testdata:upstream_cc_generated_subject
field error=(none)
field ownership=(empty)
field recognized=True
subject //core/quality/testdata:upstream_cc_no_context_generated_subject
field error=(none)
field ownership=(empty)
field recognized=True
subject //core/quality/testdata:upstream_cc_sourceless_subject
field error=(none)
field ownership=(empty)
field recognized=True
subject //core/quality/testdata:upstream_cc_subject
field error=(none)
field ownership=c:upstream_hello.h;cpp:upstream_hello.cc
field recognized=True
subject //core/quality/testdata:upstream_go_generated_subject
field error=(none)
field ownership=(empty)
field recognized=True
subject //core/quality/testdata:upstream_go_subject
field error=(none)
field ownership=go:format_dirty.go
field recognized=True
subject //core/quality/testdata:upstream_go_test_subject
field error=(none)
field ownership=go:pass_test.go
field recognized=True
subject //core/quality/testdata:upstream_perl_binary_subject
field error=(none)
field ownership=perl:real_clean_perl
field recognized=True
subject //core/quality/testdata:upstream_python_binary_subject
field error=(none)
field ownership=python:real_clean.py
field recognized=True
subject //core/quality/testdata:upstream_python_library_subject
field error=(none)
field ownership=python:lint_dirty.py
field recognized=True
subject //core/quality/testdata:upstream_python_venv_subject
field error=(none)
field ownership=(empty)
field recognized=True
subject //core/quality/testdata:upstream_rust_subject
field error=(none)
field ownership=rust:upstream_clean.rs
field recognized=True
subject //core/quality/testdata:upstream_shell_binary_subject
field error=(none)
field ownership=shell:lint_dirty.sh
field recognized=True
subject //core/quality/testdata:upstream_shell_extensionless_subject
field error=(none)
field ownership=shell:extensionless_dirty
field recognized=True
subject //core/quality/testdata:upstream_shell_library_extensionless_subject
field error=(none)
field ownership=shell:extensionless_dirty
field recognized=True
subject //core/quality/testdata:upstream_shell_library_subject
field error=(none)
field ownership=shell:clean.sh
field recognized=True
subject //core/quality/testdata:upstream_shell_python_subject
field error=(none)
field ownership=python:real_clean.py
field recognized=True"""

UPSTREAM_CGO_OWNERSHIP_OBSERVATIONS = """subject //core/quality/testdata:upstream_cgo_subject
field error=(none)
field ownership=c:add.c,add.h;go:cgo.go
field recognized=True"""

UPSTREAM_ANDROID_OWNERSHIP_OBSERVATIONS = """subject //core/quality/testdata:upstream_java_android_subject
field error=(none)
field ownership=java:Screen.java
field recognized=True
subject //core/quality/testdata:upstream_kotlin_android_subject
field error=(none)
field ownership=kotlin:Screen.kt
field recognized=True"""

def upstream_ownership_tests(name, subjects):
    """Instantiates the upstream ownership probe test."""
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = subjects,
        expected_observations = UPSTREAM_OWNERSHIP_OBSERVATIONS,
    )

def upstream_android_ownership_tests(name, subjects, size):
    """Instantiates the upstream ownership probe test for Android library subjects."""
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = subjects,
        expected_observations = UPSTREAM_ANDROID_OWNERSHIP_OBSERVATIONS,
    )

def upstream_cgo_ownership_tests(name, subjects, size):
    """Instantiates the upstream ownership probe test for cgo subjects."""
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = subjects,
        expected_observations = UPSTREAM_CGO_OWNERSHIP_OBSERVATIONS,
    )
