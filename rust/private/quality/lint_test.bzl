"""Clippy as a test: fails when clippy reports a finding on a Rust target."""

load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_symlink_executable_name")
load(":rust_clippy.bzl", "DxClippyInfo", "dx_clippy_aspect")

_DIAGNOSTICS_ENV = "DX_CLIPPY_DIAGNOSTICS"
_DEBT_ENV = "DX_CLIPPY_DEBT"
_DEBT_KEY_ENV = "DX_CLIPPY_DEBT_KEY"
_HOST_ENV = "DX_CLIPPY_HOST"
_CANONICAL_HOST_ENV = "DX_CLIPPY_CANONICAL_HOST"
_BATCH_ENV = "DX_CLIPPY_BATCH"

DxLintInfo = provider(
    doc = "What a lint test checks, for lint_update to record its clippy debt.",
    fields = {
        "diagnostics": "list of File: the clippy diagnostics of the targets",
        "key": "string: the pkg:name key of the targets in the clippy debt table",
    },
)

def _lint_impl(ctx):
    diagnostics = []
    for target in ctx.attr.targets:
        found = target[DxClippyInfo].diagnostics
        if not found:
            fail("%s: clippy does not lint this target" % target.label)
        diagnostics.extend(found)
    checker = ctx.executable._checker
    executable = ctx.actions.declare_file(dx_symlink_executable_name(ctx.label.name, checker))
    ctx.actions.symlink(output = executable, target_file = checker, is_executable = True)
    runfiles = ctx.runfiles(files = [executable] + diagnostics).merge(ctx.attr._checker[DefaultInfo].default_runfiles)
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo({
            _DEBT_ENV: " ".join(ctx.attr.debt),
            _DEBT_KEY_ENV: ctx.attr.debt_key,
            _DIAGNOSTICS_ENV: " ".join([rlocation_path(ctx, f) for f in diagnostics]),
            _HOST_ENV: ctx.attr.host,
            _CANONICAL_HOST_ENV: ctx.attr.canonical_host,
        }),
        OutputGroupInfo(clippy_diagnostics = depset(diagnostics)),
        DxLintInfo(diagnostics = diagnostics, key = ctx.attr.debt_key),
    ]

_ATTRS = {
    "_checker": attr.label(
        default = Label("//rust/private/tools/clippy_findings"),
        executable = True,
        cfg = "target",
    ),
    "canonical_host": attr.string(
        doc = "The platform key of the host whose counts the other hosts' extras are measured against.",
        mandatory = True,
    ),
    "debt": attr.string_list(
        doc = "The host/lint=count findings the targets may keep.",
    ),
    "debt_key": attr.string(
        doc = "The pkg:name key of the targets in the clippy debt table.",
    ),
    "host": attr.string(
        doc = "The platform key of the host the test runs on.",
    ),
    "targets": attr.label_list(
        doc = "Rust crates and tests to lint.",
        allow_empty = False,
        aspects = [dx_clippy_aspect],
        mandatory = True,
        providers = [[rust_common.crate_info], [rust_common.test_crate_info]],
    ),
}

lint_test = rule(
    implementation = _lint_impl,
    doc = "Runs clippy with the build's clippy flags on targets and fails on any finding the debt does not allow.",
    test = True,
    attrs = _ATTRS,
)

lint_binary = rule(
    implementation = _lint_impl,
    doc = "The lint_test check as a non-test executable.",
    executable = True,
    attrs = _ATTRS,
)

def _platform_transition_impl(_settings, attr):
    return {"//command_line_option:platforms": str(attr.platform)}

_platform_transition = transition(
    implementation = _platform_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

cross_lint_test = rule(
    implementation = _lint_impl,
    doc = "The lint_test check with clippy run for platform, so host-gated code is linted on every host from one machine.",
    test = True,
    attrs = _ATTRS | {
        "platform": attr.label(
            doc = "The platform clippy lints the targets for.",
            mandatory = True,
        ),
        "targets": attr.label_list(
            doc = "Rust crates and tests to lint for platform.",
            allow_empty = False,
            aspects = [dx_clippy_aspect],
            cfg = _platform_transition,
            mandatory = True,
            providers = [[rust_common.crate_info], [rust_common.test_crate_info]],
        ),
    },
)

def _update_impl(ctx):
    checker = ctx.executable._checker
    executable = ctx.actions.declare_file(dx_symlink_executable_name(ctx.label.name, checker))
    ctx.actions.symlink(output = executable, target_file = checker, is_executable = True)
    diagnostics = []
    entries = []
    for test in ctx.attr.tests:
        info = test[DxLintInfo]
        diagnostics.extend(info.diagnostics)
        entries.append("%s=%s" % (info.key, ",".join([rlocation_path(ctx, f) for f in info.diagnostics])))
    runfiles = ctx.runfiles(files = [executable] + diagnostics).merge(ctx.attr._checker[DefaultInfo].default_runfiles)
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo({
            _BATCH_ENV: " ".join(entries),
            _HOST_ENV: ctx.attr.host,
            _CANONICAL_HOST_ENV: ctx.attr.canonical_host,
        }),
    ]

lint_update = rule(
    implementation = _update_impl,
    doc = "Records the clippy debt of many lint tests on this host in one write of the table; run it with --update.",
    executable = True,
    attrs = {
        "_checker": _ATTRS["_checker"],
        "canonical_host": _ATTRS["canonical_host"],
        "host": _ATTRS["host"],
        "tests": attr.label_list(
            doc = "The lint_test targets to record.",
            allow_empty = False,
            mandatory = True,
            providers = [DxLintInfo],
        ),
    },
)
