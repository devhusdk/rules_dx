"""The ocaml_signature rule: compiles one .mli file."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load(":compile.bzl", "COMPILE_ATTRS", "LIBRARY_ATTRS", "TOOLCHAIN_TYPE", "capitalized", "compile_signature", "linked_files", "member_info", "source_scope")
load(":deps.bzl", "deps_depset", "merge_deps")
load(":providers.bzl", "OCamlDepsInfo", "OCamlSignatureInfo")

visibility(["//ocaml/private"])

def _ocaml_signature_impl(ctx):
    src = ctx.file.src
    merged = merge_deps(ctx.attr.deps + ctx.attr.open)
    deps = merged.deps
    name = capitalized(ctx.attr.module_name or src.basename.removesuffix("." + src.extension))
    member = member_info(ctx, name)
    module = member.modname if member else name
    scope = source_scope(ctx, module + "__interface_siblings", member, deps.sigs)
    signature = compile_signature(ctx, module, src, scope)
    linked = linked_files(signature.aliases)
    return [
        DefaultInfo(files = depset([signature.cmi]), runfiles = ctx.runfiles().merge_all(merged.runfiles)),
        signature,
        OCamlDepsInfo(
            sigs = deps_depset([signature.cmi] + scope.own, deps.sigs),
            cli_link_deps = deps_depset(linked.structs, deps.cli_link_deps),
            archives = deps_depset(transitive = deps.archives),
            afiles = deps_depset(transitive = deps.afiles),
            ofiles = deps_depset(linked.ofiles, deps.ofiles),
            cc_dsos = deps_depset(transitive = deps.cc_dsos),
            dllibs = deps_depset(transitive = deps.dllibs),
        ),
        cc_common.merge_cc_infos(cc_infos = merged.ccinfos),
        OutputGroupInfo(
            cmti = depset([signature.cmti] if signature.cmti else []),
            ppx_rewritten = depset([signature.cmti] if signature.cmti and ctx.attr.ppx else []),
        ),
    ] + ([member] if member else [])

ocaml_signature = rule(
    implementation = _ocaml_signature_impl,
    doc = "Compiles one OCaml interface.",
    attrs = COMPILE_ATTRS | LIBRARY_ATTRS | {
        "src": attr.label(allow_single_file = [".mli"], mandatory = True, doc = "The .mli file."),
        "deps": attr.label_list(providers = [OCamlDepsInfo], doc = "The OCaml targets the interface names."),
    },
    provides = [OCamlSignatureInfo, OCamlDepsInfo, CcInfo],
    toolchains = [TOOLCHAIN_TYPE],
)
