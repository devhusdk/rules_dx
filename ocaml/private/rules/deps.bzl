"""Merges the OCaml and C providers of an OCaml target's dependencies in link order."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cc//cc/common:cc_shared_library_info.bzl", "CcSharedLibraryInfo")
load(":providers.bzl", "OCamlCcInfo", "OCamlCodepsInfo", "OCamlDepsInfo", "OCamlImportInfo", "OCamlLibraryInfo", "OCamlSignatureInfo")

visibility(["//ocaml/private"])

DEPS_ORDER = "postorder"

LINKED_PROVIDERS = [[OCamlDepsInfo], [CcInfo], [CcSharedLibraryInfo]]

_DEPS_FIELDS = [
    "sigs",
    "cli_link_deps",
    "link_archives_deps",
    "archives",
    "structs",
    "astructs",
    "afiles",
    "ofiles",
    "cmxs",
    "cmts",
    "cmtis",
    "srcs",
    "paths",
    "jsoo_runtimes",
    "cc_dsos",
]

_CODEPS_FIELDS = [
    "sigs",
    "cli_link_deps",
    "link_archives_deps",
    "archives",
    "structs",
    "astructs",
    "afiles",
    "ofiles",
    "cmts",
    "cmtis",
    "paths",
    "jsoo_runtimes",
]

def deps_depset(direct = [], transitive = []):
    """Returns a depset in the order OCaml link lines need: every dependency before its dependents."""
    return depset(direct, order = DEPS_ORDER, transitive = transitive)

def _collect(lists, info, fields):
    for field in fields:
        value = getattr(info, field)
        if value != None and value != []:
            lists[field].append(value)

def merge_deps(targets):
    """Returns the depsets, runfiles, interfaces and CcInfo lists of the targets, in their order."""
    lists = {field: [] for field in _DEPS_FIELDS}
    runfiles = []
    mli = []
    ccinfos = []
    ccinfos_archived = []
    for target in targets:
        if OCamlDepsInfo in target:
            runfiles.append(target[DefaultInfo].default_runfiles)
            _collect(lists, target[OCamlDepsInfo], _DEPS_FIELDS)
        if OCamlSignatureInfo in target:
            mli.append(target[OCamlSignatureInfo].mli)
        if OCamlCodepsInfo in target:
            _collect(lists, target[OCamlCodepsInfo], _CODEPS_FIELDS)
        if OCamlCcInfo in target:
            ccinfos.append(target[OCamlCcInfo].direct)
            ccinfos_archived.append(target[OCamlCcInfo].archived)
        if CcSharedLibraryInfo in target:
            lists["cc_dsos"].append(target[DefaultInfo].files)
        if CcInfo in target:
            if OCamlLibraryInfo in target or OCamlImportInfo in target:
                ccinfos_archived.append(target[CcInfo])
            ccinfos.append(target[CcInfo])
    return struct(
        deps = struct(**lists),
        runfiles = runfiles,
        mli = mli,
        ccinfos = ccinfos,
        ccinfos_archived = ccinfos_archived,
    )
