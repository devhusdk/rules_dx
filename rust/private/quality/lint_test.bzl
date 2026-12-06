"""Clippy as a test: fails when clippy reports a finding on a Rust target, on this host or on every host in CLIPPY_HOSTS."""

load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_symlink_executable_name")
load(":host.bzl", "CLIPPY_HOSTS")
load(":rust_clippy.bzl", "DxClippyInfo", "dx_clippy_aspect")

_LINTED_ENV = "DX_CLIPPY_LINTED"
_CI_ONLY_ENV = "DX_CLIPPY_CI_ONLY"
_DEBT_ENV = "DX_CLIPPY_DEBT"
_UPDATE_TARGET_ENV = "DX_CLIPPY_UPDATE_TARGET"
_CANONICAL_HOST_ENV = "DX_CLIPPY_CANONICAL_HOST"
_BATCH_ENV = "DX_CLIPPY_BATCH"

DxLintInfo = provider(
    doc = "What a lint test checks, for lint_update to record its clippy debt.",
    fields = {
        "diagnostics": "list of File: the clippy diagnostics of the targets on every linted host",
        "entries": "list of string: host/key=rlocation,... for each linted host",
    },
)

DxCcRsInfo = provider(
    doc = "The target-configuration cargo build scripts under a Rust target that compile C with cc-rs.",
    fields = {"build_scripts": "depset of Label"},
)

_CC_RS_CRATES = ["cc", "cmake"]

def _runs_cc_rs(script):
    if rust_common.dep_info not in script:
        return False
    return any([crate.name in _CC_RS_CRATES for crate in script[rust_common.dep_info].transitive_crates.to_list()])

def _cc_rs_aspect_impl(target, ctx):
    attr = ctx.rule.attr
    if ctx.rule.kind == "cargo_build_script":
        return [DxCcRsInfo(build_scripts = depset([target.label] if _runs_cc_rs(attr.script) else []))]
    deps = []
    for name in ["deps", "crate", "upstream"]:
        value = getattr(attr, name, None)
        for dep in value if type(value) == "list" else [value] if value else []:
            if DxCcRsInfo in dep:
                deps.append(dep[DxCcRsInfo].build_scripts)
    return [DxCcRsInfo(build_scripts = depset(transitive = deps))]

_cc_rs_aspect = aspect(
    implementation = _cc_rs_aspect_impl,
    attr_aspects = ["deps", "crate", "upstream"],
    doc = "Finds the cargo build scripts under a Rust target that compile C for the target with cc-rs.",
    provides = [DxCcRsInfo],
)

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

def _lint(ctx, hosts):
    diagnostics = []
    entries = []
    ci_only = []
    for host, targets in hosts.items():
        reason = CLIPPY_HOSTS[host].cc_rs_ci_only if host in CLIPPY_HOSTS and host != ctx.attr.host else None
        build_scripts = depset(transitive = [target[DxCcRsInfo].build_scripts for target in targets if DxCcRsInfo in target]).to_list() if reason else []
        if build_scripts:
            ci_only.append("%s=%s" % (host, ",".join([str(label) for label in build_scripts])))
            continue
        found = _diagnostics(ctx, host, targets)
        diagnostics.extend(found)
        entries.append("%s/%s=%s" % (host, ctx.attr.debt_key, _rlocations(ctx, found)))
    checker = ctx.executable._checker
    executable = ctx.actions.declare_file(dx_symlink_executable_name(ctx.label.name, checker))
    ctx.actions.symlink(output = executable, target_file = checker, is_executable = True)
    runfiles = ctx.runfiles(files = [executable] + diagnostics).merge(ctx.attr._checker[DefaultInfo].default_runfiles)
    env = {
        _CANONICAL_HOST_ENV: ctx.attr.canonical_host,
        _CI_ONLY_ENV: " ".join(ci_only),
        _DEBT_ENV: " ".join(ctx.attr.debt),
        _LINTED_ENV: " ".join(entries),
        _UPDATE_TARGET_ENV: _test_label(ctx.label),
    }
    env_file = ctx.actions.declare_file(ctx.label.name + ".clippy_env.json")
    ctx.actions.write(output = env_file, content = json.encode(env))
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo(env),
        OutputGroupInfo(clippy_diagnostics = depset(diagnostics), clippy_env = depset([env_file])),
        DxLintInfo(diagnostics = diagnostics, entries = entries),
    ]

def _host_lint_impl(ctx):
    return _lint(ctx, {ctx.attr.host: ctx.attr.targets})

def _all_hosts_lint_impl(ctx):
    return _lint(ctx, ctx.split_attr.targets)

def _all_hosts_transition_impl(settings, attr):
    platforms = "//command_line_option:platforms"
    return {
        host: {platforms: settings[platforms] if host == attr.host else str(row.platform)}
        for host, row in CLIPPY_HOSTS.items()
    }

_all_hosts_transition = transition(
    implementation = _all_hosts_transition_impl,
    inputs = ["//command_line_option:platforms"],
    outputs = ["//command_line_option:platforms"],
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

_ALL_HOSTS_ATTRS = _ATTRS | {
    "targets": attr.label_list(
        doc = "Rust crates and tests to lint for every host in CLIPPY_HOSTS.",
        allow_empty = False,
        aspects = [dx_clippy_aspect, _cc_rs_aspect],
        cfg = _all_hosts_transition,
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

all_hosts_lint_test = rule(
    implementation = _all_hosts_lint_impl,
    doc = "The lint_test check with clippy run for every host in CLIPPY_HOSTS, so host-gated code is linted for each host from one machine; a host whose cc-rs build scripts cannot run from here is left to its own CI.",
    test = True,
    attrs = _ALL_HOSTS_ATTRS,
)

all_hosts_lint_binary = rule(
    implementation = _all_hosts_lint_impl,
    doc = "The all_hosts_lint_test check as a non-test executable.",
    executable = True,
    attrs = _ALL_HOSTS_ATTRS,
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
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo({
            _BATCH_ENV: " ".join(entries),
            _CANONICAL_HOST_ENV: ctx.attr.canonical_host,
            _UPDATE_TARGET_ENV: _test_label(ctx.label),
        }),
    ]

lint_update = rule(
    implementation = _update_impl,
    doc = "Records the clippy debt of many lint tests on every host they lint in one write of the table; run it with --update.",
    executable = True,
    attrs = {
        "_checker": _ATTRS["_checker"],
        "canonical_host": _ATTRS["canonical_host"],
        "tests": attr.label_list(
            doc = "The lint tests to record.",
            allow_empty = False,
            mandatory = True,
            providers = [DxLintInfo],
        ),
    },
)
