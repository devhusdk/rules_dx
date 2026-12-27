"""Merges the OCaml and C providers of an OCaml target's dependencies in link order."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cc//cc/common:cc_shared_library_info.bzl", "CcSharedLibraryInfo")
load(":providers.bzl", "OCamlDepsInfo")

visibility(["//ocaml/private"])

DEPS_ORDER = "postorder"

LINKED_PROVIDERS = [[OCamlDepsInfo], [CcInfo], [CcSharedLibraryInfo]]

_DEPS_FIELDS = [
    "sigs",
    "cli_link_deps",
    "archives",
    "afiles",
    "ofiles",
    "cc_dsos",
    "dllibs",
]

def deps_depset(direct = [], transitive = []):
    """Returns a depset in the order OCaml link lines need: every dependency before its dependents."""
    return depset(direct, order = DEPS_ORDER, transitive = transitive)

def merge_deps(targets):
    """Returns the depsets, runfiles and CcInfo lists of the targets, in their order."""
    lists = {field: [] for field in _DEPS_FIELDS}
    runfiles = []
    ccinfos = []
    for target in targets:
        if OCamlDepsInfo in target:
            runfiles.append(target[DefaultInfo].default_runfiles)
            for field in _DEPS_FIELDS:
                lists[field].append(getattr(target[OCamlDepsInfo], field))
        if CcSharedLibraryInfo in target:
            lists["cc_dsos"].append(target[DefaultInfo].files)
        if CcInfo in target:
            ccinfos.append(target[CcInfo])
    return struct(deps = struct(**lists), runfiles = runfiles, ccinfos = ccinfos)
