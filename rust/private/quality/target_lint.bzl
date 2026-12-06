"""Gives every rules_dx Rust target generated lint tests that hold it to its clippy debt on this host and, under --config=clippy_all_hosts on a host that lints the others, on each other host."""

load("@bazel_skylib//rules:common_settings.bzl", "bool_flag")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load(":clippy_debt.bzl", "CLIPPY_DEBT")
load(":host.bzl", "CLIPPY_ALL_HOSTS_CONFIG", "CLIPPY_ALL_HOSTS_TAG", "CLIPPY_CANONICAL_HOST", "CLIPPY_HOSTS", "CLIPPY_LINT_TAG")
load(":lint_test.bzl", "cross_lint_test", "lint_test", "lint_update")

_HOME_REPO = Label("//:MODULE.bazel").repo_name

_ALL_HOSTS = "all_hosts"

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

def rust_lint_update(name, targets):
    """Declares name, which records the clippy debt of the Rust targets on this host, and under --config=clippy_all_hosts on each other host too, in one write of the table: tools/dx run //pkg:name -- --update."""
    if native.repo_name() != _HOME_REPO:
        return
    lint_update(
        name = name,
        tests = [target + "_lint_test" for target in targets] + select({
            _all_hosts_from(host): [_cross_name(target, lint_host) for target in targets for lint_host in CLIPPY_HOSTS if lint_host != host]
            for host in _linters()
        } | {"//conditions:default": []}),
        canonical_host = CLIPPY_CANONICAL_HOST,
        tags = ["manual"],
        testonly = True,
    )
