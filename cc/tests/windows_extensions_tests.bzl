"""The checks on which tags of the cc_windows extension count."""

load("//cc/private/toolchain:windows_extensions.bzl", "selected_tags")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

visibility("private")

def _module(name, is_root = False, hosts = [], runtime = [], sdk = []):
    return struct(
        name = name,
        is_root = is_root,
        tags = struct(host_tools = [struct(hosts = value) for value in hosts], msvc_runtime = runtime, windows_sdk = sdk),
    )

_OWNER = _module("rules_dx", runtime = ["shipped runtime"], sdk = ["shipped sdk"])

_ALL = ["arm64", "x64"]

_CASES = {
    "a dependency adds a host to those of the root": (dict(hosts = [["x64"]]), dict(hosts = [["arm64"]]), (_ALL, "shipped runtime", "shipped sdk")),
    "a dependency cannot narrow an empty list of the root": (dict(hosts = [[]]), dict(hosts = [["x64"]]), (_ALL, "shipped runtime", "shipped sdk")),
    "a dependency cannot narrow the default hosts": (dict(), dict(hosts = [["x64"]]), (_ALL, "shipped runtime", "shipped sdk")),
    "a dependency's repositories are ignored": (dict(), dict(runtime = ["other", "another"], sdk = ["other", "another"]), (_ALL, "shipped runtime", "shipped sdk")),
    "an unknown host of a dependency is ignored": (dict(hosts = [["x64"]]), dict(hosts = [["mips"]]), (["x64"], "shipped runtime", "shipped sdk")),
    "the root narrows the hosts and replaces the repositories": (dict(hosts = [["arm64"]], runtime = ["own runtime"], sdk = ["own sdk"]), dict(runtime = ["other"], sdk = ["other"]), (["arm64"], "own runtime", "own sdk")),
}

def _checks():
    checks = []
    for case, (root, dependency, expected) in _CASES.items():
        selected = selected_tags([_module("app", is_root = True, **root), _module("dep", **dependency), _OWNER])
        checks.append(expect_equal(case, (selected.hosts, selected.msvc_runtime, selected.windows_sdk), expected))
    return checks

windows_extensions_tests = load_tests(_checks)
