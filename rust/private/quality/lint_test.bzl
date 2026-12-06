"""Clippy as a test: fails when clippy reports a finding on a Rust target, on this host or, cross-built from it, on another host in CLIPPY_HOSTS."""

load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_symlink_executable_name")
load(":host.bzl", "CLIPPY_HOSTS")
load(":rust_clippy.bzl", "DxClippyInfo", "dx_clippy_aspect")

_LINTED_ENV = "DX_CLIPPY_LINTED"
_DEBT_FILE_ENV = "DX_CLIPPY_DEBT_FILE"
_UPDATE_COMMAND_ENV = "DX_CLIPPY_UPDATE_COMMAND"
_HOST_UPDATE_COMMAND_ENV = "DX_CLIPPY_HOST_UPDATE_COMMAND"
_CANONICAL_HOST_ENV = "DX_CLIPPY_CANONICAL_HOST"
_BATCH_ENV = "DX_CLIPPY_BATCH"
_CROSS_LINT = str(Label("//rust/private/quality:cross_lint"))

DxLintInfo = provider(
    doc = "What a lint test checks, for lint_update to record its clippy debt.",
    fields = {
        "diagnostics": "list of File: the clippy diagnostics of the targets on every linted host",
        "entries": "list of string: host/key=rlocation,... for each linted host",
    },
)

def update_command(label, config = ""):
    """Returns the dx command that records the clippy debt of the lint test or lint_update label, built under the .bazelrc config when one is given."""
    option = "--bazel-option --config=%s " % config if config else ""
    return "dx run %s%s -- --update" % (option, label)

def _test_label(label):
    return "//{}:{}".format(label.package, label.name)

def _rlocations(ctx, files):
    return ",".join([rlocation_path(ctx, f) for f in files])

def _diagnostics(ctx, host, targets):
    found = []
    for target in targets:
        diagnostics = target[DxClippyInfo].diagnostics
        if not diagnostics:
            fail("%s: clippy does not lint this target" % target.label)
        for diagnostic in diagnostics:
            linked = ctx.actions.declare_file("%s.clippy/%s/%d" % (ctx.label.name, host or "unknown", len(found)))
            ctx.actions.symlink(output = linked, target_file = diagnostic)
            found.append(linked)
    return found

def _env_file(ctx, env):
    env_file = ctx.actions.declare_file(ctx.label.name + ".clippy_env.json")
    ctx.actions.write(output = env_file, content = json.encode(env))
    return env_file

def _lint(ctx, hosts, host_test = ""):
    diagnostics = []
    entries = []
    for host, targets in hosts.items():
        found = _diagnostics(ctx, host, targets)
        diagnostics.extend(found)
        entries.append("%s/%s=%s" % (host, ctx.attr.debt_key, _rlocations(ctx, found)))
    checker = ctx.executable._checker
    executable = ctx.actions.declare_file(dx_symlink_executable_name(ctx.label.name, checker))
    ctx.actions.symlink(output = executable, target_file = checker, is_executable = True)
    runfiles = ctx.runfiles(files = [executable] + diagnostics + ctx.files.debt_file).merge(ctx.attr._checker[DefaultInfo].default_runfiles)
    env = {
        _CANONICAL_HOST_ENV: ctx.attr.canonical_host,
        _DEBT_FILE_ENV: rlocation_path(ctx, ctx.file.debt_file) if ctx.file.debt_file else "",
        _LINTED_ENV: " ".join(entries),
        _HOST_UPDATE_COMMAND_ENV: update_command(host_test) if host_test else "",
        _UPDATE_COMMAND_ENV: update_command(_test_label(ctx.label), ctx.attr.config),
    }
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo(env),
        OutputGroupInfo(clippy_diagnostics = depset(diagnostics), clippy_env = depset([_env_file(ctx, env)])),
        DxLintInfo(diagnostics = diagnostics, entries = entries),
    ]

def _host_lint_impl(ctx):
    return _lint(ctx, {ctx.attr.host: ctx.attr.targets})

def _cross_lint_impl(ctx):
    return _lint(ctx, {ctx.attr.lint_host: ctx.attr.targets}, ctx.attr.host_test)

def _lint_host_transition_impl(_settings, attr):
    return {
        "//command_line_option:platforms": str(CLIPPY_HOSTS[attr.lint_host].platform),
        _CROSS_LINT: True,
    }

_lint_host_transition = transition(
    implementation = _lint_host_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms", _CROSS_LINT],
)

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
    "config": attr.string(
        doc = "The .bazelrc config the test must be run under to record its debt.",
    ),
    "debt_file": attr.label(
        doc = "The package's clippy_debt.json, which holds the findings the targets may keep.",
        allow_single_file = [".json"],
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

_CROSS_ATTRS = _ATTRS | {
    "host_test": attr.string(
        doc = "The label of the lint test that lints the targets on lint_host itself.",
    ),
    "lint_host": attr.string(
        doc = "The platform key of the host in CLIPPY_HOSTS the targets are built and linted for.",
        mandatory = True,
        values = CLIPPY_HOSTS.keys(),
    ),
    "targets": attr.label_list(
        doc = "Rust crates and tests to lint for lint_host.",
        allow_empty = False,
        aspects = [dx_clippy_aspect],
        cfg = _lint_host_transition,
        mandatory = True,
        providers = [[rust_common.crate_info], [rust_common.test_crate_info]],
    ),
}

lint_test = rule(
    implementation = _host_lint_impl,
    doc = "Runs clippy with the build's clippy flags on targets and fails on any finding the debt does not allow.",
    test = True,
    attrs = _ATTRS,
)

lint_binary = rule(
    implementation = _host_lint_impl,
    doc = "The lint_test check as a non-test executable.",
    executable = True,
    attrs = _ATTRS,
)

cross_lint_test = rule(
    implementation = _cross_lint_impl,
    doc = "The lint_test check with the targets built for lint_host, so host-gated code is linted for that host from this one.",
    test = True,
    attrs = _CROSS_ATTRS,
)

cross_lint_binary = rule(
    implementation = _cross_lint_impl,
    doc = "The cross_lint_test check as a non-test executable.",
    executable = True,
    attrs = _CROSS_ATTRS,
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
        entries.extend(info.entries)
    runfiles = ctx.runfiles(files = [executable] + diagnostics).merge(ctx.attr._checker[DefaultInfo].default_runfiles)
    env = {
        _BATCH_ENV: " ".join(entries),
        _CANONICAL_HOST_ENV: ctx.attr.canonical_host,
        _UPDATE_COMMAND_ENV: update_command(_test_label(ctx.label), ctx.attr.config),
    }
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo(env),
        OutputGroupInfo(clippy_env = depset([_env_file(ctx, env)])),
    ]

lint_update = rule(
    implementation = _update_impl,
    doc = "Records the clippy debt of many lint tests in one write of the table; run it with --update.",
    executable = True,
    attrs = {
        "_checker": _ATTRS["_checker"],
        "canonical_host": _ATTRS["canonical_host"],
        "config": _ATTRS["config"],
        "tests": attr.label_list(
            doc = "The lint tests to record.",
            allow_empty = False,
            mandatory = True,
            providers = [DxLintInfo],
        ),
    },
)
