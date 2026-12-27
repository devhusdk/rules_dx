"""Clippy as a test: fails when clippy reports a finding on a Rust target, on this host or, cross-built from it, on other hosts in CLIPPY_HOSTS."""

load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core:no_coverage.bzl", "COVERAGE_SETTINGS", "coverage_settings")
load("//core:platform_key.bzl", "target_has")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_symlink_executable_name")
load(":host.bzl", "CLIPPY_HOSTS")
load(":rust_clippy.bzl", "DxClippyInfo", "dx_clippy_aspect")

visibility(["//rust/tests", "//rust/tests/fixtures/clippy_graph"])

_LINTED_ENV = "DX_CLIPPY_LINTED"
_INCOMPATIBLE_ENV = "DX_CLIPPY_INCOMPATIBLE"
_HOME_REPO = Label("//:MODULE.bazel").repo_name
_CROSS_LINT = str(Label("//rust/private/quality:cross_lint"))

_CRATE_ATTRS = ["crate", "deps", "target_actual", "upstream", "wasm", "wasm_file"]

_CRATE_PROVIDERS = [[rust_common.crate_info], [rust_common.test_crate_info]]

_HostCratesInfo = provider(
    doc = "The clippy diagnostics of the crates a cross_lint_crates target has on the platform it is configured for.",
    fields = {"diagnostics": "list of File, empty when the crates are incompatible with the platform"},
)

_CrateOnHostInfo = provider(
    doc = "What a crate says about the platform a crate_on_host target is configured for.",
    fields = {
        "compatible": "bool: target_compatible_with admits the platform",
        "deps": "list of Label: the deps on the platform",
    },
)

LintHostsInfo = provider(
    doc = "What a crate says about the hosts in CLIPPY_HOSTS.",
    fields = {
        "absent": "dict of string to dict of Label to None: the deps a select leaves out, by platform key",
        "hosts": "list of string: the platform keys target_compatible_with admits",
    },
)

_CrateHostsInfo = provider(
    doc = "The hosts in CLIPPY_HOSTS a crate and the crates it depends on can be built for.",
    fields = {
        "declared": "list of string: the platform keys the crate says it can be built for",
        "excluded": "dict of string to Label: the crate that cannot be built for a platform key, for each key the crate or one of its dependencies excludes",
    },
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

def _check_hosts(target):
    info = target[_CrateHostsInfo]
    for host in info.declared:
        if host in info.excluded:
            fail("%s depends on %s, which target_compatible_with excludes from %s, but does not exclude %s itself. Bazel would skip its clippy lints for every other host. Add that exclusion to the target_compatible_with of %s." % (
                target.label,
                info.excluded[host],
                host,
                host,
                target.label,
            ))

def _host_lint_impl(ctx):
    for target in ctx.attr.targets:
        _check_hosts(target)
    return _lint(ctx, {ctx.attr.host: ctx.attr.targets})

def _cross_lint_impl(ctx):
    return _lint(ctx, ctx.split_attr.targets)

def _lint_hosts_transition_impl(settings, attr):
    return {
        host: coverage_settings(settings) | {
            "//command_line_option:platforms": str(CLIPPY_HOSTS[host].platform),
            _CROSS_LINT: True,
        }
        for host in attr.platforms
        if host != attr.host
    }

_lint_hosts_transition = transition(
    implementation = _lint_hosts_transition_impl,
    inputs = COVERAGE_SETTINGS,
    outputs = ["//command_line_option:platforms", _CROSS_LINT] + COVERAGE_SETTINGS,
)

_CONSTRAINTS_ATTRS = {
    "constraints": attr.label_list(
        doc = "Constraint values, or a select of them.",
        providers = [platform_common.ConstraintValueInfo],
    ),
}

def _matches(ctx):
    return all([target_has(ctx, constraint) for constraint in ctx.attr.constraints])

def _every_host_transition_impl(_settings, _attr):
    return {
        host: {
            "//command_line_option:platforms": str(row.platform),
            _CROSS_LINT: True,
        }
        for host, row in CLIPPY_HOSTS.items()
    }

_every_host_transition = transition(
    implementation = _every_host_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms", _CROSS_LINT],
)

def _crate_on_host_impl(ctx):
    return [_CrateOnHostInfo(
        compatible = _matches(ctx),
        deps = [ctx.package_relative_label(dep) for dep in ctx.attr.deps],
    )]

crate_on_host = rule(
    implementation = _crate_on_host_impl,
    doc = "The target_compatible_with and the deps of a crate on one platform. It holds the deps as strings, so it does not configure them.",
    attrs = _CONSTRAINTS_ATTRS | {
        "deps": attr.string_list(
            doc = "The deps of the crate when they are a select.",
        ),
    },
    provides = [_CrateOnHostInfo],
)

def _lint_hosts_impl(ctx):
    crates = {host: crate[_CrateOnHostInfo] for host, crate in ctx.split_attr.crate.items()}
    selected = {dep: None for crate in crates.values() for dep in crate.deps}
    return [LintHostsInfo(
        absent = {host: {dep: None for dep in selected if dep not in crate.deps} for host, crate in crates.items()},
        hosts = [host for host, crate in crates.items() if crate.compatible],
    )]

lint_hosts = rule(
    implementation = _lint_hosts_impl,
    doc = "What a crate says about each host, for the aspect_hints of the crate. The crate itself is not configured for the other hosts.",
    attrs = {
        "crate": attr.label(
            doc = "The crate_on_host of the crate.",
            cfg = _every_host_transition,
            mandatory = True,
            providers = [_CrateOnHostInfo],
        ),
    },
    provides = [LintHostsInfo],
)

def _in_home_repo(ctx):
    return ctx.rule.label.repo_name == _HOME_REPO

def _lint_hosts_info(attrs):
    for hint in attrs.aspect_hints:
        if LintHostsInfo in hint:
            return hint[LintHostsInfo]
    return LintHostsInfo(absent = {}, hosts = CLIPPY_HOSTS.keys())

def _crate_hosts_aspect_impl(target, ctx):
    info = _lint_hosts_info(ctx.rule.attr)
    excluded = {host: target.label for host in CLIPPY_HOSTS if host not in info.hosts}
    if getattr(ctx.rule.attr, "platforms", None):
        return [_CrateHostsInfo(declared = [], excluded = excluded)]
    for name in _CRATE_ATTRS:
        value = getattr(ctx.rule.attr, name, None)
        for dep in value if type(value) == "list" else [value]:
            if type(dep) == "Target" and _CrateHostsInfo in dep:
                excluded = {
                    host: crate
                    for host, crate in dep[_CrateHostsInfo].excluded.items()
                    if dep.label not in info.absent.get(host, {})
                } | excluded
    return [_CrateHostsInfo(declared = info.hosts, excluded = excluded)]

_crate_hosts_aspect = aspect(
    implementation = _crate_hosts_aspect_impl,
    attr_aspects = _CRATE_ATTRS,
    propagation_predicate = _in_home_repo,
    doc = "Collects the hosts a crate is excluded from by its own target_compatible_with and by that of the crates it depends on.",
    provides = [_CrateHostsInfo],
)

def _platform_match_impl(ctx):
    return [config_common.FeatureFlagInfo(value = "true" if _matches(ctx) else "false")]

platform_match = rule(
    implementation = _platform_match_impl,
    doc = "A feature flag that is true when the target platform has every one of constraints, as target_compatible_with requires.",
    attrs = _CONSTRAINTS_ATTRS,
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
        aspects = [dx_clippy_aspect, _crate_hosts_aspect],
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
