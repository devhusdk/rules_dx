"""Gives every rules_dx Rust target generated lint tests that hold it to its clippy debt on this host and, under --config=clippy_all_hosts on a host that lints the others, on each other host."""

load("@bazel_skylib//rules:common_settings.bzl", "bool_flag", "bool_setting")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load(":clippy_debt.bzl", "CLIPPY_DEBT")
load(":host.bzl", "CLIPPY_ALL_HOSTS_CONFIG", "CLIPPY_ALL_HOSTS_TAG", "CLIPPY_CANONICAL_HOST", "CLIPPY_HOSTS", "CLIPPY_LINT_TAG")
load(":lint_test.bzl", "cross_lint_test", "lint_test", "lint_update")

_HOME_REPO = Label("//:MODULE.bazel").repo_name

_ALL_HOSTS = "all_hosts"

_CROSS_LINT = "cross_lint"

_CROSS_LINT_ON = Label("//rust/private/quality:cross_lint_on")

def clippy_debt(key):
    """Returns the host/lint=count entries CLIPPY_DEBT lists for the target key pkg:name."""
    return [
        "%s/%s=%d" % (host, lint, count)
        for host, targets in CLIPPY_DEBT.items()
        for lint, count in targets.get(key, {}).items()
    ]

def clippy_host():
    """Returns a select for the platform key of the host a lint test runs on, empty when it is not one of the HOST_PLATFORMS."""
    return select({Label("//core/env:" + host): host for host in HOST_PLATFORMS} | {"//conditions:default": ""})

def _linters():
    return [host for host, row in CLIPPY_HOSTS.items() if row.lints_other_hosts]

def _all_hosts_from(host):
    return Label("//rust/private/quality:%s_from_%s" % (_ALL_HOSTS, host))

def clippy_all_hosts_settings():
    """Declares the all_hosts flag that --config=clippy_all_hosts sets, and one config_setting per host that lints the others for when it is set there."""
    bool_flag(
        name = _ALL_HOSTS,
        build_setting_default = False,
    )
    for host in _linters():
        native.config_setting(
            name = "%s_from_%s" % (_ALL_HOSTS, host),
            constraint_values = platform_constraints(host),
            flag_values = {":" + _ALL_HOSTS: "true"},
            visibility = ["//:__subpackages__"],
        )

def cross_lint_setting():
    """Declares cross_lint, which only the per-host lint transition sets, cross_lint_on, which matches it, and cross_lint_<host>, which matches it on each host and so specializes a select branch on that host's platform key."""
    bool_setting(
        name = _CROSS_LINT,
        build_setting_default = False,
    )
    native.config_setting(
        name = _CROSS_LINT + "_on",
        flag_values = {":" + _CROSS_LINT: "true"},
        visibility = ["//visibility:public"],
    )
    for host in CLIPPY_HOSTS:
        native.config_setting(
            name = "%s_%s" % (_CROSS_LINT, host),
            constraint_values = platform_constraints(host),
            flag_values = {":" + _CROSS_LINT: "true"},
            visibility = ["//visibility:public"],
        )

def cross_lint_branches(value):
    """Returns select branches that pick value under the per-host lint transition, for a select whose other keys match platform keys."""
    return {Label("//rust/private/quality:%s_%s" % (_CROSS_LINT, host)): value for host in CLIPPY_HOSTS}

def cross_lint_compile_only(kwargs):
    """Returns kwargs with data, env, args and link_deps emptied under the per-host lint transition, since clippy only compiles the crate and its runtime and link inputs may need toolchains that host lacks from this one; a select stays as given, and so does data while env or args is a select that may expand it."""
    out = dict(kwargs)
    selected = [key for key in ("env", "args") if type(out.get(key)) == "select"]
    for key, empty in (("data", []), ("env", {}), ("args", []), ("link_deps", [])):
        value = out.get(key)
        if value == None or type(value) == "select" or (key == "data" and selected):
            continue
        out[key] = select({_CROSS_LINT_ON: empty, "//conditions:default": value})
    return out

def cross_lint_compatible_with(lint_host):
    """Returns a select that makes the lint test for lint_host compatible only under --config=clippy_all_hosts on another host that lints the others; incompatible tests skip analysis of their targets."""
    return select({
        _all_hosts_from(host): [] if host != lint_host else ["@platforms//:incompatible"]
        for host in _linters()
    } | {"//conditions:default": ["@platforms//:incompatible"]})

def _cross_name(name, lint_host):
    return "%s_%s_lint_test" % (name, lint_host)

def rust_target_lint(name, tags = None):
    """Declares <name>_lint_test, which runs clippy on the rules_dx Rust target name for this host, and <name>_<host>_lint_test for each host, which runs it for that host under --config=clippy_all_hosts; all are manual when the target is."""
    if native.repo_name() != _HOME_REPO:
        return
    key = native.package_name() + ":" + name
    common = dict(
        size = "small",
        targets = [":" + name],
        debt = clippy_debt(key),
        debt_key = key,
        host = clippy_host(),
        canonical_host = CLIPPY_CANONICAL_HOST,
        visibility = ["//:__subpackages__"],
    )
    manual = [tag for tag in tags or [] if tag == "manual"]
    lint_test(name = name + "_lint_test", tags = [CLIPPY_LINT_TAG] + manual, **common)
    for lint_host in CLIPPY_HOSTS:
        cross_lint_test(
            name = _cross_name(name, lint_host),
            config = CLIPPY_ALL_HOSTS_CONFIG,
            host_test = "//%s:%s_lint_test" % (native.package_name(), name),
            lint_host = lint_host,
            tags = [CLIPPY_LINT_TAG, CLIPPY_ALL_HOSTS_TAG] + manual,
            target_compatible_with = cross_lint_compatible_with(lint_host),
            **common
        )

def _lint_update_name(name, lint_host):
    return "%s_%s_lint_update" % (name.removesuffix("_lint_update"), lint_host)

def rust_lint_update(name, targets):
    """Declares name, which records the clippy debt of the Rust targets on this host, and <name>_<host>_lint_update for each host, with name's own _lint_update suffix dropped, which records it for that host under --config=clippy_all_hosts and is incompatible where that host's lint tests are; `tools/dx run --bazel-option --config=clippy_all_hosts //pkg:name //pkg:<name>_<host>_lint_update... -- --update` records them all, canonical host first since the others are recorded against it, and skips the hosts it cannot build."""
    if native.repo_name() != _HOME_REPO:
        return
    lint_update(
        name = name,
        tests = [target + "_lint_test" for target in targets],
        canonical_host = CLIPPY_CANONICAL_HOST,
        tags = ["manual"],
        testonly = True,
    )
    for lint_host in CLIPPY_HOSTS:
        lint_update(
            name = _lint_update_name(name, lint_host),
            tests = [_cross_name(target, lint_host) for target in targets],
            canonical_host = CLIPPY_CANONICAL_HOST,
            config = CLIPPY_ALL_HOSTS_CONFIG,
            tags = ["manual", CLIPPY_ALL_HOSTS_TAG],
            testonly = True,
        )
