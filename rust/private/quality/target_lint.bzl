"""Gives every rules_dx Rust target generated lint tests that fail on any clippy finding on this host and, under --config=clippy_all_hosts on a host that lints the others, on every other host."""

load("@bazel_skylib//rules:common_settings.bzl", "bool_flag", "bool_setting")
load("//core:platform.bzl", "package_relative_label")
load("//core:platform_key.bzl", "only_on", "platform_constraints")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/quality:pipeline.bzl", "skipped_linters")
load(":host.bzl", "CLIPPY_ALL_HOSTS_TAG", "CLIPPY_HOSTS", "CLIPPY_LINT_TAG")
load(":lint_test.bzl", "crate_on_host", "cross_lint_crates", "cross_lint_test", "lint_hosts", "lint_test", "platform_match")

visibility(["//rust/private", "//rust/tests", "//tools/testing/conformance"])

_HOME_REPO = Label("//:MODULE.bazel").repo_name

_ALL_HOSTS = "all_hosts"

_CROSS_LINT = "cross_lint"

_CROSS_LINT_ON = Label("//rust/private/quality:cross_lint_on")

_LOCATION_FUNCTIONS = [
    prefix + suffix
    for prefix in ["location", "execpath", "rootpath", "rlocationpath"]
    for suffix in ["", "s"]
]

_NO_COVERAGE = "no-coverage"

def clippy_host():
    """Returns a select for the platform key of the host a lint test runs on, empty when it is not one of the HOST_PLATFORMS."""
    return select({Label("//core/env:" + host): host for host in HOST_PLATFORMS} | {"//conditions:default": ""})

def _linters():
    return [host for host, row in CLIPPY_HOSTS.items() if row.lints_other_hosts]

def _all_hosts_from(host):
    return Label("//rust/private/quality:%s_from_%s" % (_ALL_HOSTS, host))

def clippy_all_hosts_settings(name):
    """Declares the all_hosts flag that --config=clippy_all_hosts sets, and one config_setting per host that lints the others for when it is set there."""
    bool_flag(
        name = name,
        build_setting_default = False,
    )
    for host in _linters():
        native.config_setting(
            name = "%s_from_%s" % (name, host),
            constraint_values = platform_constraints(host),
            flag_values = {":" + name: "true"},
            visibility = ["//:__subpackages__"],
        )

def cross_lint_setting(name):
    """Declares cross_lint, which only the per-host lint transition sets, cross_lint_on, which matches it, and cross_lint_<host>, which matches it on each host and so specializes a select branch on that host's platform key."""
    bool_setting(
        name = name,
        build_setting_default = False,
    )
    native.config_setting(
        name = name + "_on",
        flag_values = {":" + name: "true"},
        visibility = ["//visibility:public"],
    )
    for host in CLIPPY_HOSTS:
        native.config_setting(
            name = "%s_%s" % (name, host),
            constraint_values = platform_constraints(host),
            flag_values = {":" + name: "true"},
            visibility = ["//visibility:public"],
        )

def cross_lint_branches(value):
    """Returns select branches that pick value under the per-host lint transition, for a select whose other keys match platform keys."""
    return {Label("//rust/private/quality:%s_%s" % (_CROSS_LINT, host)): value for host in CLIPPY_HOSTS}

def _location_labels(value):
    """Returns the Labels that $(rlocationpath <label>) and the other location functions in value name."""
    calls = [part.partition(")")[0].partition(" ") for part in value.split("$(")[1:]]
    return [package_relative_label(label.strip()) for function, _, label in calls if function in _LOCATION_FUNCTIONS]

def compile_data(data, rustc_env):
    """Returns the data labels rustc needs to compile the crate: those whose location rustc_env expands, or all of data when rustc_env is a select, whose values a macro cannot read."""
    if type(rustc_env) == "select":
        return data
    if type(data) != "list":
        return []
    named = [label for value in (rustc_env or {}).values() for label in _location_labels(value)]
    return [label for label in data if package_relative_label(label) in named]

def cross_lint_compile_only(kwargs):
    """Returns kwargs with env, args, link_deps and the data rustc_env does not name emptied under the per-host lint transition; selects stay as given, and so does data when env, args or rustc_env is a select."""
    out = dict(kwargs)
    selected = [key for key in ("env", "args") if type(out.get(key)) == "select"]
    for key, empty in (("data", compile_data(kwargs.get("data"), kwargs.get("rustc_env"))), ("env", {}), ("args", []), ("link_deps", [])):
        value = out.get(key)
        if value == None or type(value) == "select" or (key == "data" and selected):
            continue
        out[key] = select({_CROSS_LINT_ON: empty, "//conditions:default": value})
    return out

def cross_lint_targets(name, target, target_compatible_with = None):
    """Returns the cross_lint_test targets that lint target, through a cross_lint_crates named after name when target_compatible_with can make it incompatible with a lint host."""
    if not target_compatible_with:
        return [target]
    common = dict(
        tags = ["manual", CLIPPY_ALL_HOSTS_TAG],
        testonly = True,
        visibility = ["//visibility:private"],
    )
    platform_match(
        name = name + "_platform_match",
        constraints = target_compatible_with,
        **common,
    )
    native.config_setting(
        name = name + "_compatible",
        flag_values = {":" + name + "_platform_match": "true"},
        **common,
    )
    cross_lint_crates(
        name = name + "_crates",
        crates = select({":" + name + "_compatible": [target], "//conditions:default": []}),
        **common,
    )
    return [":" + name + "_crates"]

def with_lint_hosts(name, kwargs):
    """Returns the kwargs of the rules_dx target name, with the hosts that target_compatible_with admits and those a select in deps leaves a dependency out for in aspect_hints, where the lint tests of the target and its dependents read them."""
    if native.repo_name() != _HOME_REPO:
        return kwargs
    constraints = kwargs.get("target_compatible_with")
    deps = kwargs.get("deps")
    selected = type(deps) == "select"
    if not constraints and not selected:
        return kwargs
    hint = name + "_lint_hosts"
    common = dict(
        tags = ["manual"],
        testonly = False,
        visibility = ["//visibility:private"],
    )
    crate_on_host(
        name = hint + "_crate",
        constraints = constraints,
        deps = deps if selected else None,
        **common,
    )
    lint_hosts(
        name = hint,
        crate = ":" + hint + "_crate",
        **common,
    )
    return kwargs | {"aspect_hints": (kwargs.get("aspect_hints") or []) + [":" + hint]}

def rust_lint_tests(name, kwargs, compatible_with = None):
    """Declares <name>_lint_test, which runs clippy on the rules_dx Rust target name for this host, and <name>_cross_lint_test, which runs it for every other host under --config=clippy_all_hosts, unless the target is tagged no-lint or no-lint-clippy; kwargs are those of the target. Both are manual when the target is. An incompatible test skips analysis of its targets. compatible_with limits <name>_lint_test when the target does not carry the target_compatible_with in kwargs."""
    tags = kwargs.get("tags") or []
    if native.repo_name() != _HOME_REPO or "no-lint" in tags or "clippy" in skipped_linters(tags):
        return
    manual = [tag for tag in tags if tag == "manual"]
    lint_test(
        name = name + "_lint_test",
        size = "small",
        host = clippy_host(),
        tags = [CLIPPY_LINT_TAG, _NO_COVERAGE] + manual,
        target_compatible_with = compatible_with,
        targets = [":" + name],
        visibility = ["//:__subpackages__"],
    )
    cross_name = name + "_cross_lint_test"
    cross_lint_test(
        name = cross_name,
        size = "small",
        host = clippy_host(),
        platforms = CLIPPY_HOSTS.keys(),
        tags = [CLIPPY_LINT_TAG, CLIPPY_ALL_HOSTS_TAG, _NO_COVERAGE] + manual,
        target_compatible_with = only_on([_all_hosts_from(host) for host in _linters()]),
        targets = cross_lint_targets(cross_name, ":" + name, kwargs.get("target_compatible_with")),
        visibility = ["//:__subpackages__"],
    )

def rust_target_lint(name, kwargs, checked_target = None):
    """Declares the rust_lint_tests of checked_target, or of name when it is None, and returns the kwargs of name as with_lint_hosts does."""
    rust_lint_tests(checked_target or name, kwargs)
    return with_lint_hosts(name, kwargs)
