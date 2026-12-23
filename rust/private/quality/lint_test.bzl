"""Clippy as a test: fails when clippy reports a finding on a Rust target, on this host or, cross-built from it, on other hosts in CLIPPY_HOSTS."""

load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core:platform_key.bzl", "target_has")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_symlink_executable_name")
load(":host.bzl", "CLIPPY_HOSTS")
load(":rust_clippy.bzl", "DxClippyInfo", "dx_clippy_aspect")

visibility(["//rust/tests", "//rust/tests/fixtures/clippy_graph"])

_LINTED_ENV = "DX_CLIPPY_LINTED"
_INCOMPATIBLE_ENV = "DX_CLIPPY_INCOMPATIBLE"
_CROSS_LINT = str(Label("//rust/private/quality:cross_lint"))

_CRATE_PROVIDERS = [[rust_common.crate_info], [rust_common.test_crate_info]]

_HostCratesInfo = provider(
    doc = "The clippy diagnostics of the crates a cross_lint_crates target has on the platform it is configured for.",
    fields = {"diagnostics": "list of File, empty when the crates are incompatible with the platform"},
)

def _rlocations(ctx, files):
    return ",".join([rlocation_path(ctx, f) for f in files])

def _target_diagnostics(target):
    if _HostCratesInfo in target:
        return target[_HostCratesInfo].diagnostics
    diagnostics = target[DxClippyInfo].diagnostics
    if not diagnostics:
        fail("%s: clippy does not lint this target" % target.label)
    return diagnostics

def _diagnostics(ctx, host, targets):
    found = []
    for diagnostic in [f for target in targets for f in _target_diagnostics(target)]:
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
    incompatible = []
    for host, targets in hosts.items():
        found = _diagnostics(ctx, host, targets)
        if not found:
            incompatible.append(host)
            continue
        diagnostics.extend(found)
        entries.append("%s=%s" % (host, _rlocations(ctx, found)))
    checker = ctx.executable._checker
    executable = ctx.actions.declare_file(dx_symlink_executable_name(ctx.label.name, checker))
    ctx.actions.symlink(output = executable, target_file = checker, is_executable = True)
    runfiles = ctx.runfiles(files = [executable] + diagnostics).merge(ctx.attr._checker[DefaultInfo].default_runfiles)
    env = {_LINTED_ENV: " ".join(entries), _INCOMPATIBLE_ENV: " ".join(incompatible)}
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo(env),
        OutputGroupInfo(clippy_diagnostics = depset(diagnostics), clippy_env = depset([_env_file(ctx, env)])),
    ]

def _host_lint_impl(ctx):
    return _lint(ctx, {ctx.attr.host: ctx.attr.targets})

def _cross_lint_impl(ctx):
    return _lint(ctx, ctx.split_attr.targets)

def _lint_hosts_transition_impl(_settings, attr):
    return {
        host: {
            "//command_line_option:platforms": str(CLIPPY_HOSTS[host].platform),
            _CROSS_LINT: True,
        }
        for host in attr.platforms
        if host != attr.host
    }

_lint_hosts_transition = transition(
    implementation = _lint_hosts_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms", _CROSS_LINT],
)

def _platform_match_impl(ctx):
    matches = all([target_has(ctx, constraint) for constraint in ctx.attr.constraints])
    return [config_common.FeatureFlagInfo(value = "true" if matches else "false")]

platform_match = rule(
    implementation = _platform_match_impl,
    doc = "A feature flag that is true when the target platform has every one of constraints, as target_compatible_with requires.",
    attrs = {
        "constraints": attr.label_list(
            doc = "Constraint values, or a select of them.",
            providers = [platform_common.ConstraintValueInfo],
        ),
    },
)

def _cross_lint_crates_impl(ctx):
    return [_HostCratesInfo(diagnostics = [f for crate in ctx.attr.crates for f in _target_diagnostics(crate)])]

cross_lint_crates = rule(
    implementation = _cross_lint_crates_impl,
    doc = "Crates for cross_lint_test that a select leaves out on a platform they are incompatible with, where Bazel would skip a test that depends on them, for every host.",
    attrs = {
        "crates": attr.label_list(
            doc = "Rust crates and tests to lint, none when they are incompatible with the target platform.",
            aspects = [dx_clippy_aspect],
            mandatory = True,
            providers = _CRATE_PROVIDERS,
        ),
    },
    provides = [_HostCratesInfo],
)

_CHECKER_ATTRS = {
    "_checker": attr.label(
        default = Label("//rust/private/tools/clippy_findings"),
        executable = True,
        cfg = "target",
    ),
}

_ATTRS = _CHECKER_ATTRS | {
    "host": attr.string(
        doc = "The platform key of the host the test runs on.",
    ),
    "targets": attr.label_list(
        doc = "Rust crates and tests to lint.",
        allow_empty = False,
        aspects = [dx_clippy_aspect],
        mandatory = True,
        providers = _CRATE_PROVIDERS,
    ),
}

_CROSS_ATTRS = _CHECKER_ATTRS | {
    "host": attr.string(
        doc = "The platform key in platforms to leave out, because a lint_test on that host lints for it.",
    ),
    "platforms": attr.string_list(
        doc = "The platform keys of the hosts in CLIPPY_HOSTS the targets are built and linted for.",
        mandatory = True,
    ),
    "targets": attr.label_list(
        doc = "Rust crates and tests, or cross_lint_crates of them, to lint for each of platforms.",
        allow_empty = False,
        aspects = [dx_clippy_aspect],
        cfg = _lint_hosts_transition,
        mandatory = True,
        providers = _CRATE_PROVIDERS + [[_HostCratesInfo]],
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
    doc = "The lint_test check with the targets built for each of platforms, so host-gated code is linted for those hosts from this one.",
    test = True,
    attrs = _CROSS_ATTRS,
)

cross_lint_binary = rule(
    implementation = _cross_lint_impl,
    doc = "The cross_lint_test check as a non-test executable.",
    executable = True,
    attrs = _CROSS_ATTRS,
)
