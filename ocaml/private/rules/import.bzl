"""The ocaml_import rule: one prebuilt OCaml package from the toolchain distribution."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load(":deps.bzl", "deps_depset", "merge_deps")
load(":providers.bzl", "OCamlArchiveInfo", "OCamlCcInfo", "OCamlDepsInfo", "OCamlImportInfo")

visibility("public")

def _ocaml_import_impl(ctx):
    merged = merge_deps(ctx.attr.deps + ctx.attr.cc_deps)
    deps = merged.deps
    archive = ctx.file.archive
    ctx.actions.do_nothing(mnemonic = "ocaml_import", inputs = depset())
    cc_info = cc_common.merge_cc_infos(cc_infos = merged.ccinfos)
    return [
        DefaultInfo(),
        OCamlArchiveInfo(archive = archive),
        OCamlDepsInfo(
            sigs = deps_depset(ctx.files.sigs, deps.sigs),
            cli_link_deps = deps_depset([archive], deps.cli_link_deps),
            link_archives_deps = deps_depset([archive], deps.link_archives_deps),
            archives = deps_depset([archive], deps.archives),
            structs = deps_depset(transitive = deps.structs),
            astructs = deps_depset(transitive = deps.astructs),
            afiles = deps_depset(ctx.files.afiles, deps.afiles),
            ofiles = deps_depset(transitive = deps.ofiles),
            cmxs = deps_depset(ctx.files.cmxs, deps.cmxs),
            cmts = deps_depset(transitive = deps.cmts),
            cmtis = deps_depset(transitive = deps.cmtis),
            paths = deps_depset([ctx.files.sigs[0].dirname] if ctx.files.sigs else [], deps.paths),
        ),
        cc_info,
        OCamlCcInfo(direct = cc_info, archived = cc_common.merge_cc_infos(cc_infos = merged.ccinfos_archived)),
        OCamlImportInfo(name = ctx.label.name),
        OutputGroupInfo(archive = depset([archive])),
    ]

ocaml_import = rule(
    implementation = _ocaml_import_impl,
    doc = "Imports one prebuilt OCaml package: its archive, interfaces and C libraries.",
    attrs = {
        "archive": attr.label(allow_single_file = True, mandatory = True, doc = "The .cma or .cmxa archive."),
        "afiles": attr.label_list(allow_files = True, doc = "The .a files a .cmxa archive links."),
        "sigs": attr.label_list(allow_files = True, doc = "The .cmi and .cmx files modules compile against."),
        "cmxs": attr.label(allow_single_file = True, doc = "The .cmxs plugin."),
        "deps": attr.label_list(providers = [[OCamlImportInfo], [CcInfo]], doc = "The packages this package needs."),
        "cc_deps": attr.label_list(providers = [CcInfo], doc = "The C libraries the package's stubs need."),
    },
    provides = [OCamlImportInfo, OCamlArchiveInfo],
    toolchains = [Label("//ocaml:toolchain_type")],
)
