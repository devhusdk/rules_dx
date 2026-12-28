"""Tests that the PowerShell quality hook stages modules from depsets, data-only modules included."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/quality/testdata:request_args.bzl", "quality_requests")
load("//core/testing:defs.bzl", "target_test")
load("//powershell/private/quality:powershell.bzl", "real_powershell_lint_aspect")

visibility("private")

_PKG = "powershell/tests/quality"

def _one_write(env, writes, suffix):
    found = [content for (name, content) in writes.items() if name.endswith(suffix)]
    asserts.equals(env, 1, len(found), "one write ending in %s among %s" % (suffix, sorted(writes.keys())))
    return found[0] if len(found) == 1 else ""

def _module_staging_check(env, target):
    writes = {a.outputs.to_list()[0].basename: a.content for a in target.actions if a.mnemonic in ["FileWrite", "ParameterFileWrite"]}
    requests = quality_requests(target.actions)
    asserts.equals(env, 1, len(requests), "one request")
    request = requests[0].doc if len(requests) == 1 else {}
    asserts.equals(env, [], request.get("resolves", []), "request carries flattened resolves")
    tool = request.get("tools", {}).get("psscriptanalyzer", {})
    asserts.true(env, {"key": "DX_PWSH_MODULE_ROOTS_FILE", "value": "dx-psscriptanalyzer/module-roots.txt"} in tool.get("env", []), "analyzer env does not name the module roots file")
    staged = [entry["mirror_rel"] for entry in tool.get("files", [])]
    asserts.true(env, "dx-psscriptanalyzer/module-roots.txt" in staged, "module roots file is not staged: %s" % staged)

    roots = sorted([line for line in _one_write(env, writes, "-powershell-module-roots.txt").splitlines() if line])
    asserts.equals(env, [_PKG + "/data", _PKG + "/lib"], roots, "module roots")

    resolve_lists = request.get("resolve_lists", [])
    asserts.equals(env, 1, len(resolve_lists), "one resolve list")
    lines = [line for entry in resolve_lists for line in requests[0].lists[entry["list"]] if line]
    listed = [line.split("\t")[0] for line in lines]
    for want in [_PKG + "/data/DataMod/DataMod.psm1", _PKG + "/data/DataMod/DataMod.types.ps1xml", _PKG + "/lib/DepMod/DepMod.psm1"]:
        asserts.true(env, want in listed, "resolve list misses %s" % want)
    asserts.equals(env, [], [path for path in listed if "_toolchains__" in path or (path.startswith("external/") and path.split(".")[-1] not in ["ps1", "psd1", "psm1"])], "resolve list holds the pwsh runtime or another repository's data")

module_staging_test = target_test(
    _module_staging_check,
    extra_target_under_test_aspects = [real_powershell_lint_aspect],
)
