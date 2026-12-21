"""Clippy as a test: fails when clippy reports a finding on a Rust target, on this host or, cross-built from it, on another host in CLIPPY_HOSTS."""

load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_symlink_executable_name")
load(":host.bzl", "CLIPPY_HOSTS")
load(":rust_clippy.bzl", "DxClippyInfo", "dx_clippy_aspect")

visibility(["//rust/tests", "//rust/tests/fixtures/clippy_graph"])

_LINTED_ENV = "DX_CLIPPY_LINTED"
_CROSS_LINT = str(Label("//rust/private/quality:cross_lint"))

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

def _lint(ctx, hosts):
    diagnostics = []
    entries = []
    for host, targets in hosts.items():
        found = _diagnostics(ctx, host, targets)
        diagnostics.extend(found)
        entries.append("%s=%s" % (host, _rlocations(ctx, found)))
    checker = ctx.executable._checker
    executable = ctx.actions.declare_file(dx_symlink_executable_name(ctx.label.name, checker))
    ctx.actions.symlink(output = executable, target_file = checker, is_executable = True)
    runfiles = ctx.runfiles(files = [executable] + diagnostics).merge(ctx.attr._checker[DefaultInfo].default_runfiles)
    env = {_LINTED_ENV: " ".join(entries)}
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo(env),
        OutputGroupInfo(clippy_diagnostics = depset(diagnostics), clippy_env = depset([_env_file(ctx, env)])),
    ]

def _host_lint_impl(ctx):
    return _lint(ctx, {ctx.attr.host: ctx.attr.targets})

def _cross_lint_impl(ctx):
    return _lint(ctx, {ctx.attr.lint_host: ctx.attr.targets})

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
    doc = "Runs clippy with the build's clippy flags on targets and fails on any finding.",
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
